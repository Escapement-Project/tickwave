//! What a capture takes from a recording saved before, as the Open page takes it (site/setup.ts;
//! testdata/view/setup.json): its channels' names, units and order, those it opens without, and its
//! decoders. A channel is the capture's where the instrument has one name for both.

use std::path::PathBuf;

use escapement_tickwave_format::annotations::{self, Analysis};
use escapement_tickwave_format::header::ChannelKind;
use escapement_tickwave_words::{tr, tr_n};

use crate::annotation_bundle::{files, footer};
use crate::carry::decoders;
use crate::explain::Failure;
use crate::folders::filename;
use crate::sidecar::Sidecar;
use crate::source::{Hand, Source};

/// A channel as the recording has it.
#[derive(Clone, Debug)]
pub struct Named {
    pub name: String,
    /// The instrument's name for it.
    pub source_name: String,
    /// An analog channel's; None for a digital one.
    pub unit: Option<String>,
}

/// The setup a recording holds.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The recording, as words name it.
    pub file: String,
    pub channels: Vec<Named>,
    /// The channels it opens with, in their order; None for every one.
    pub shown: Option<Vec<String>>,
    pub decoders: Vec<Analysis>,
    /// The decoders it opens without a row, by their ids.
    pub hidden: Vec<String>,
}

/// A channel of the capture that takes one: its own name, the one its list gives it now, whether it's
/// analog, and whether it was worked out from others here, which no setup changes.
#[derive(Clone, Debug)]
pub struct Channel {
    pub source: String,
    pub name: String,
    pub analog: bool,
    pub worked_out: bool,
}

/// A channel of the capture as a setup leaves it, by its own name. One the setup doesn't know is left
/// out, under the name it has.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub source: String,
    pub given: Option<Given>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    pub name: String,
    pub unit: Option<String>,
    pub hidden: bool,
}

/// What a capture takes of a setup: every channel it was captured with, in order, the decoders reading
/// them by the capture's names, the ids of those hidden, and what that comes to in words.
#[derive(Clone, Debug)]
pub struct Taken {
    pub rows: Vec<Row>,
    pub decoders: Vec<Analysis>,
    pub hidden: Vec<String>,
    pub said: String,
}

impl Setup {
    /// The setup of the recording at `path`, with the sidecar beside it, else the one it bundles;
    /// or why it can't be read, in words.
    pub fn read(path: PathBuf) -> Result<Self, String> {
        let file = filename(&path);
        let source = Source::from(path.clone());
        let failed = |error| Failure::of_open(&error, &file).words();
        let bytes = source.bytes().map_err(|error| failed(error.into()))?;
        let footer = footer(&*bytes).map_err(failed)?;
        let header = &footer.header;
        let sidecar = match Hand::load(None, &source).sidecar? {
            Some(beside) => Some(beside),
            None => (files(&*bytes, &footer).map_err(failed)?)
                .map(|files| Sidecar::from_bundle(path, files))
                .transpose()?,
        };
        let (view, decoders) = match &sidecar {
            Some(s) => {
                let view = annotations::view(&s.hand, header).ok().flatten();
                let (tables, _) = annotations::analyses(&s.hand, &s.included(), header);
                (view.unwrap_or_default(), tables)
            }
            None => Default::default(),
        };
        let channels = (header.channels.iter())
            .filter_map(|c| {
                Some(Named {
                    name: c.name.clone(),
                    source_name: c.source_name.clone(),
                    unit: match &c.data {
                        ChannelKind::Analog { unit, .. } => Some(unit.clone()),
                        ChannelKind::Digital { .. } => None,
                        // A later version's kind, which no capture has.
                        ChannelKind::Other { .. } => return None,
                    },
                })
            })
            .collect();
        Ok(Self {
            file,
            channels,
            shown: view.channels,
            decoders,
            hidden: view.hidden_decoders,
        })
    }

    /// What `capture` takes of it, or why it takes nothing.
    pub fn on(&self, capture: &[Channel]) -> Result<Taken, String> {
        let shown = |c: &Named| (self.shown.as_ref()).is_none_or(|s| s.contains(&c.name));
        let place = |c: &Named| {
            let shown = self.shown.iter().flatten().position(|s| *s == c.name);
            shown.unwrap_or(usize::MAX)
        };
        let own = || capture.iter().filter(|c| !c.worked_out);
        let mut named: Vec<&Named> = self.channels.iter().collect();
        named.sort_by_key(|c| place(c));
        let mut matched: Vec<(&Channel, &Named)> = Vec::new();
        for n in named {
            let is = |c: &&Channel| c.source == n.source_name && c.analog == n.unit.is_some();
            let taken = |c: &Channel| matched.iter().any(|(m, _)| m.source == c.source);
            if let Some(c) = own().find(is).filter(|c| !taken(c)) {
                matched.push((c, n));
            }
        }
        if matched.is_empty() {
            return Err(tr!(
                "{file} has none of this capture's channels, so nothing changed.",
                file = self.file
            ));
        }
        let known = |c: &Channel| matched.iter().any(|(m, _)| m.source == c.source);
        let rest: Vec<&Channel> = own().filter(|c| !known(c)).collect();
        // A name one of the others has already stays with it.
        let free = |n: &Named| capture.iter().all(|c| known(c) || c.name != n.name);
        let given = matched.iter().map(|(c, n)| Row {
            source: c.source.clone(),
            given: Some(Given {
                name: if free(n) { &n.name } else { &c.source }.clone(),
                unit: n.unit.clone(),
                hidden: !shown(n),
            }),
        });
        let left_out = rest.iter().map(|c| Row {
            source: c.source.clone(),
            given: None,
        });
        let decoders = decoders(&self.decoders, |name| {
            let (c, _) = matched.iter().find(|(_, n)| n.name == name)?;
            Some(c.source.clone())
        });
        let away: Vec<String> = (decoders.iter().map(|d| d.id.clone()))
            .filter(|id| self.hidden.contains(id))
            .collect();
        let hidden = matched.iter().filter(|(_, n)| !shown(n)).count();
        let on = (decoders.len(), away.len());
        Ok(Taken {
            rows: given.chain(left_out).collect(),
            said: self.said((matched.len(), rest.len()), hidden, on),
            decoders,
            hidden: away,
        })
    }

    /// Of the capture's channels `matched` are in the setup and `out` aren't.
    fn said(&self, (matched, out): (usize, usize), hidden: usize, on: (usize, usize)) -> String {
        let (channels, all) = (matched + out, self.decoders.len());
        let (decoders, away) = on;
        let with = match decoders {
            _ if all == 0 => String::new(),
            n if n == all => tr_n!(n, ", with {n} decoder", ", with {n} decoders", n),
            n => tr_n!(
                all,
                ", with {n} of its {all} decoder",
                ", with {n} of its {all} decoders",
                n,
                all
            ),
        };
        let away = match away {
            0 => String::new(),
            _ if decoders == 1 => tr!(", hidden").into(),
            n => tr_n!(n, ", {n} of them hidden", n),
        };
        let hides = match hidden {
            0 => String::new(),
            n if n == matched => String::new(),
            n if out == 0 => {
                let says = tr_n!(n, "The file Save writes hides {n} of them.", n);
                format!(" {says}")
            }
            n => {
                let says = tr_n!(
                    n,
                    "The file Save writes hides {n} of the {matched}.",
                    n,
                    matched
                );
                format!(" {says}")
            }
        };
        let out = match (out, all) {
            (0, _) => String::new(),
            (n, 0) => tr_n!(n, ", the other one left out", ", the other {n} left out", n),
            (n, _) => tr_n!(
                n,
                ", and the other channel left out",
                ", and the other {n} channels left out",
                n
            ),
        };
        tr_n!(
            channels,
            "{matched} of {of} channel set up as in {file}{with}{away}{out}.{hides}",
            "{matched} of {of} channels set up as in {file}{with}{away}{out}.{hides}",
            matched,
            of = channels,
            file = self.file,
            with,
            away,
            out,
            hides
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Every case of testdata/view/setup.json, which the page's setup.test.ts reads too.
    #[test]
    fn a_setup_is_taken_as_the_page_takes_it() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/view/setup.json"
        );
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = table["cases"].as_array().unwrap();
        assert!(cases.len() >= 6, "{} cases", cases.len());
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let s = &case["setup"];
            let setup = Setup {
                file: text(&s["file"]),
                channels: (s["channels"].as_array().unwrap().iter())
                    .map(|c| Named {
                        name: text(&c["name"]),
                        source_name: text(&c["sourceName"]),
                        unit: c["unit"].as_str().map(str::to_owned),
                    })
                    .collect(),
                shown: serde_json::from_value(s["shown"].clone()).unwrap(),
                decoders: serde_json::from_value(s["decoders"].clone()).unwrap(),
                hidden: serde_json::from_value(s["hidden"].clone()).unwrap(),
            };
            let capture: Vec<Channel> = (case["capture"].as_array().unwrap().iter())
                .map(|c| Channel {
                    source: text(&c["source"]),
                    name: text(&c["name"]),
                    analog: c["analog"].as_bool().unwrap(),
                    worked_out: false,
                })
                .collect();
            let got = match setup.on(&capture) {
                Err(why) => json!({ "refused": why }),
                Ok(t) => {
                    let rows: Vec<Value> = (t.rows.iter())
                        .map(|r| {
                            let given = r.given.as_ref().map(
                                |g| json!({"name": g.name, "unit": g.unit, "hidden": g.hidden}),
                            );
                            json!({"source": r.source, "given": given})
                        })
                        .collect();
                    json!({"rows": rows, "decoders": t.decoders, "hidden": t.hidden, "said": t.said})
                }
            };
            assert_eq!(got, case["expect"], "{name}");
        }
    }
}
