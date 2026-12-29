//! What the decoders that run have for a persistence view to be taken at (`persistence::Holds`).

use std::cell::LazyCell;
use std::collections::BTreeMap;

use super::{Hit, Lane, Running, SearchFor, foot};
use crate::persistence::Decoder;
use escapement_tickwave_decode::recipe::Input;
use escapement_tickwave_decode::{KindDecl, KindId};

impl Running {
    /// Each decoder, in the order of the recipe, with the wires it's read from and how many of
    /// each kind there are so far. A decode record counts the kinds of a row together, so one that
    /// shares its row is given all of the row's: a view of it may turn out empty.
    pub fn laid(&self) -> Vec<Decoder> {
        let found = LazyCell::new(|| self.errors_found());
        let decoder = |k: usize| {
            let lane = &self.lanes[k];
            let kinds = (0..).map(KindId).zip(&lane.schema.kinds);
            Decoder {
                id: self.host.name(lane.id).to_owned(),
                shown: lane.name.clone(),
                on: self.read_from(lane.root),
                kinds: kinds
                    .map(|(id, kind)| (kind.name.to_string(), self.of_kind(k, id, kind, &found)))
                    .collect(),
            }
        };
        self.in_table_order().into_iter().map(decoder).collect()
    }

    /// The ports of wire analysis lane `k`, in its decoder's order, and the channel on each.
    fn read_from(&self, k: usize) -> Vec<(String, String)> {
        let id = self.lanes[k].id;
        let name = self.host.name(id);
        let table = self.recipe.analyses.iter().find(|a| a.id == name);
        let ports = self.host.definition(id).ports.iter();
        let on =
            ports.filter_map(
                |p| match table?.inputs.iter().find(|(port, _)| *port == p.name)? {
                    (port, Input::Channel(channel)) => Some((port.clone(), channel.clone())),
                    _ => None,
                },
            );
        on.collect()
    }

    /// How many errors of each lane's kinds the search for them has found so far.
    fn errors_found(&self) -> BTreeMap<(usize, KindId), u64> {
        let mut found = BTreeMap::new();
        let hits = self.search(SearchFor::Errors).map(|s| s.rows(None));
        for hit in hits.into_iter().flatten() {
            if let Hit::Item(lane, m) = hit {
                *found.entry((lane, m.id.kind)).or_default() += 1;
            }
        }
        found
    }

    fn of_kind(
        &self,
        k: usize,
        id: KindId,
        kind: &KindDecl,
        found: &BTreeMap<(usize, KindId), u64>,
    ) -> u64 {
        let lane: &Lane = &self.lanes[k];
        let counts = lane.counting(true);
        if let Some(n) = counts.of_kind(id) {
            return n;
        }
        let shares = (lane.schema.kinds.iter()).filter(|other| other.row == kind.row);
        if !kind.error || shares.count() == 1 {
            return foot::whole(counts, kind.row);
        }
        found.get(&(k, id)).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::Decoder;
    use crate::decoding::walk::tests::{UARTS, bound_to, opened, recorded, sample, swd};
    use crate::decoding::{Change, DecodeOptions, SearchFor};
    use escapement_tickwave_decode::Notation;
    use escapement_tickwave_decode::recipe::Recipe;

    const TWO: &str = r#"
[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWDIO = "SWDIO", SWCLK = "SWCLK" }
[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "wire" } }
"#;

    fn counts(decoders: &[Decoder]) -> BTreeMap<String, u64> {
        let of = |d: &Decoder| {
            let kinds = d
                .kinds
                .iter()
                .map(|(kind, n)| (format!("{}/{kind}", d.id), *n));
            kinds.collect::<Vec<_>>()
        };
        decoders.iter().flat_map(of).collect()
    }

    /// How many of each kind there are, as the pass counts them; by a record, as many as their row
    /// has, or of an error none before one is found. A stacked decoder has the wires of the one
    /// under it, in the order of its ports.
    #[test]
    fn a_decoder_says_what_it_has_of_each_kind() {
        let r = |file| bound_to(&opened(file, None), TWO, &DecodeOptions::default());
        let mut passed = r(swd(40));
        let before = passed.laid();
        while passed.host.step().unwrap() | passed.after_step() {}
        let on = [("SWCLK", "SWCLK"), ("SWDIO", "SWDIO")].map(|(p, c)| (p.into(), c.into()));
        let wires: Vec<_> = before.iter().map(|d| (d.id.as_str(), &d.on[..])).collect();
        assert_eq!(wires, [("wire", &on[..]), ("sessions", &on[..])]);
        assert!(counts(&before).values().all(|&n| n == 0));

        let recorded = r(recorded(&swd(40), TWO, 64));
        let (now, by_record) = (counts(&passed.laid()), counts(&recorded.laid()));
        for (kind, n, row) in [
            ("wire/transfer", 40, 40),
            ("wire/turnaround", 27, 40),
            ("wire/bad-ack", 0, 0),
        ] {
            assert_eq!((now[kind], by_record[kind]), (n, row), "{kind}");
        }
    }

    /// A decoder named anew is called that, and what a view may be taken at of it stays, as it does
    /// however values are written.
    #[test]
    fn a_name_or_a_notation_changes_nothing_a_view_is_taken_at() {
        let mut r = bound_to(&opened(swd(40), None), TWO, &DecodeOptions::default());
        while r.host.step().unwrap() | r.after_step() {}
        let was = r.laid();
        r.write_values(Notation::Binary);
        assert_eq!(r.laid(), was);

        let registry = escapement_tickwave_decoders::recipe::registry();
        let mut recipe = Recipe::parse(TWO).unwrap();
        let name = Change::Name(0, Some("Port".into()));
        assert_eq!(r.apply(name, &mut recipe, &mut None, &registry), None);
        let mut named = was;
        named[0].shown = "Port".into();
        assert_eq!(r.laid(), named);
    }

    /// By a record, errors whose kinds share a row are counted by lane and kind as they are found.
    #[test]
    fn a_records_errors_are_counted_as_they_are_found() {
        let r = |file| bound_to(&opened(file, None), UARTS, &DecodeOptions::default());
        let mut passed = r(sample("uart"));
        while passed.host.step().unwrap() | passed.after_step() {}
        let all = counts(&passed.laid());

        let mut recorded = r(recorded(&sample("uart"), UARTS, 64));
        let errors = |decoders: &[Decoder]| {
            let mut n = counts(decoders);
            n.retain(|kind, _| kind.ends_with("/framing") || kind.ends_with("/parity"));
            n
        };
        assert!(errors(&recorded.laid()).values().all(|&n| n == 0));
        recorded.find_errors();
        while !recorded.search(SearchFor::Errors).unwrap().over() {
            recorded.host.step().unwrap();
            recorded.after_step();
        }
        let found = errors(&recorded.laid());
        assert!(found.values().filter(|&&n| n > 0).count() > 1, "{found:?}");
        assert!(found.iter().all(|(kind, n)| all[kind] == *n), "{found:?}");
    }
}
