//! The decoders of a merge whose reader changed them, over those that another merge has of the same
//! recordings: the preview made anew, or what Save wrote.

use std::collections::BTreeMap;

use escapement_tickwave_egui::Expected;
use escapement_tickwave_egui::view::format::annotations::Persistence;
use escapement_tickwave_egui::view::format::annotations::persistence::Anchor;
use escapement_tickwave_format::annotations::{Analysis, Input};
use escapement_tickwave_present::free_name;

/// The decoders that the reader changed on a merge, by the names Save gives its channels.
pub struct Redone {
    /// Those it opened with.
    pub was: Vec<Analysis>,
    pub mine: Vec<Analysis>,
    /// How many of the reader's own read a channel that Save leaves out.
    pub left_out: usize,
}

pub struct Decoders {
    pub tables: Vec<Analysis>,
    /// What the other merge calls those that it calls otherwise.
    names: BTreeMap<String, String>,
}

impl Decoders {
    /// `mine`, which the reader made of `was`, where the other merge has `now`. All read the channels
    /// by its names. One that `now` alone has comes too.
    pub fn over(mine: &[Analysis], was: &[Analysis], now: &[Analysis]) -> Self {
        let mut of = Self {
            tables: Vec::new(),
            names: BTreeMap::new(),
        };
        // One may read another that is listed after it.
        for _ in was {
            for one in was {
                let called = of.called(one);
                let same = |n: &&Analysis| {
                    let id = called.id.clone();
                    called
                        == Analysis {
                            id,
                            ..(**n).clone()
                        }
                };
                let its = |n: &&Analysis| n.id == one.id && same(n);
                if let Some(n) = now.iter().find(its).or_else(|| now.iter().find(same)) {
                    of.names.insert(one.id.clone(), n.id.clone());
                }
            }
        }
        let known: Vec<String> = of.names.values().cloned().collect();
        let new = now.iter().filter(|n| !known.contains(&n.id));
        let mut taken: Vec<&str> = now.iter().map(|n| n.id.as_str()).collect();
        taken.extend(mine.iter().map(|m| m.id.as_str()));
        for own in mine {
            if !of.names.contains_key(&own.id) && now.iter().any(|n| n.id == own.id) {
                let numbered = |n| format!("{}-{n}", own.id);
                let id = free_name(&own.id, numbered, |id| taken.contains(&id));
                of.names.insert(own.id.clone(), id);
            }
        }
        of.tables = mine.iter().map(|m| of.called(m)).collect();
        of.tables.extend(new.cloned());
        of
    }

    pub fn named(&self, id: &str) -> String {
        self.names.get(id).map_or(id, String::as_str).to_owned()
    }

    fn called(&self, one: &Analysis) -> Analysis {
        let mut one = one.clone();
        one.id = self.named(&one.id);
        for input in one.inputs.values_mut() {
            if let Input::Analysis { analysis } = input {
                *analysis = self.named(analysis);
            }
        }
        one
    }

    /// `expected`, by the names those of them of a decoder's kind have here.
    pub fn expected(&self, expected: &[Expected]) -> Vec<Expected> {
        let named = |e: &Expected| match e {
            Expected::Kind { analysis, kind } => Expected::Kind {
                analysis: self.named(analysis),
                kind: kind.clone(),
            },
            Expected::Words(_) => e.clone(),
        };
        expected.iter().map(named).collect()
    }

    /// Has `view`, where it's taken at what a decoder finds, name that as it's named here.
    pub fn lay(&self, view: &mut Persistence) {
        let traces = view.traces.iter_mut().filter_map(|t| t.anchor.as_mut());
        for at in traces.chain([&mut view.anchor]) {
            if let Anchor::Decoded { analysis, .. } = at {
                *analysis = self.named(analysis);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn decoder(id: &str, reads: &serde_json::Value, rate: u32) -> Analysis {
        let table = json!({"id": id, "decoder": "uart", "version": 1, "label": null,
            "inputs": {"rx": reads}, "settings": {"baud": rate}});
        serde_json::from_value(table).unwrap()
    }

    #[test]
    fn a_changed_decoder_goes_by_what_the_other_merge_calls_it() {
        let (tx, on) = (json!("TX"), json!({"analysis": "b-uart"}));
        let was = [decoder("over", &on, 1), decoder("b-uart", &tx, 9600)];
        // Its recording is the first now, and another joined that has decoders too.
        let now = [
            decoder("over", &json!({"analysis": "uart"}), 1),
            decoder("uart", &tx, 9600),
            decoder("mine", &json!("RX"), 300),
        ];
        let changed = decoder("b-uart", &tx, 115_200);
        let mine = [changed, was[0].clone(), decoder("mine", &json!("CTS"), 50)];
        let of = Decoders::over(&mine, &was, &now);
        let expected = [
            decoder("uart", &tx, 115_200),
            now[0].clone(),
            decoder("mine-2", &json!("CTS"), 50),
            now[2].clone(),
        ];
        assert_eq!(of.tables, expected);
        // One taken out stays out.
        let of = Decoders::over(&was[..1], &was, &now[..2]);
        assert_eq!(of.tables, now[..1]);
    }
}
