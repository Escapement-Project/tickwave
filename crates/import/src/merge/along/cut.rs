//! A hand-written file cut down to what can come along into the merge, by the input's own names for
//! everything but the channels, which take the merge's.

use std::collections::BTreeSet;

use escapement_tickwave_format::annotations::overlays::LABEL_BYTES;
use escapement_tickwave_format::annotations::persistence::Anchor;
use escapement_tickwave_format::annotations::{self, Analysis};
use escapement_tickwave_words::tr_mark;
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value, value};

use super::super::trim::{Hand, put, tables, text};
use super::super::{Held, Note};
use super::own::Own;
use super::{DECODER, FULL, LISTS, Left, NO_CHANNEL, OVERLAY, Room, UNNAMED, VIEW, WRITTEN};

/// What it's cut down by.
pub struct Cut<'a> {
    pub own: &'a Own<'a>,
    /// Its `analyses` are those that come along, once `decoders` has said which.
    pub hand: Hand<'a>,
}

impl Cut<'_> {
    /// Takes out of `doc`, whose text is `hand`, what the input's own readers leave out, and says why.
    pub fn broken(&self, doc: &mut DocumentMut, hand: &str) -> Option<Note> {
        let (heads, header) = (self.own.heads(), &self.own.input.header);
        let target = |id: &str| self.own.named.get(id).map(|(a, _)| a.clone());
        let read = annotations::resolve_apart(hand, &heads, header, &target);
        let aliases = read.pending.iter().map(|(at, _)| *at);
        let written = read.annotations.iter().map(|(at, _)| *at).chain(aliases);
        let decoders = |t: &str| {
            let kept = annotations::analyses(t, &heads, header).0.into_iter();
            kept.map(|a| a.label).collect()
        };
        let overlays = |t: &str| {
            let kept = annotations::overlays(t, header).0.into_iter();
            kept.map(|o| o.label).collect()
        };
        let views = |t: &str| {
            let kept = annotations::persistences(t, &heads, header).0.into_iter();
            kept.map(|p| p.label).collect()
        };
        let kept = [
            ("annotation", written.collect()),
            ("decode", read_by(doc, "decode", decoders)),
            ("overlay", read_by(doc, "overlay", overlays)),
            ("persistence", read_by(doc, "persistence", views)),
        ];
        let mut count = 0;
        for (key, kept) in kept {
            let mut at = 0..;
            tables(doc, key, |_| {
                let stays = at.next().is_some_and(|at| kept.contains(&at));
                count += usize::from(!stays);
                stays
            });
        }
        if annotations::view(hand, header).is_err() {
            doc.remove("view");
            count += 1;
        }
        self.own.broken(Held::Table, count, read.problems.clone())
    }

    /// Leaves `doc` the decoders whose channels are all taken, and that read none that's left out.
    pub fn decoders(&mut self, doc: &mut Table, room: &mut Room, left: &mut Left) {
        let come = &mut self.hand.analyses;
        self.own.reading(come);
        let all = ids(come);
        come.truncate(room.decoders);
        self.own.reading(come);
        room.decoders -= come.len();
        let ids = ids(come);
        tables(doc, "decode", |table| {
            let is_of =
                |ids: &BTreeSet<String>| text(table, "id").is_some_and(|id| ids.contains(id));
            if !is_of(&ids) {
                let why = match is_of(&all) {
                    true => FULL,
                    false => tr_mark!("what they read isn't all taken"),
                };
                left.add(DECODER, why);
                return false;
            }
            if let Some(inputs) = table.get_mut("inputs").and_then(Item::as_table_like_mut) {
                let names: Vec<String> = inputs.iter().map(|(name, _)| name.to_owned()).collect();
                for name in names {
                    self.own.channel(inputs, &name);
                }
            }
            true
        });
    }

    pub fn annotations(&self, doc: &mut Table, left: &mut Left) {
        tables(doc, "annotation", |table| {
            let placed = self.hand.annotation(table);
            left.unless(WRITTEN, placed.and_then(|()| self.own.on(table)))
        });
    }

    pub fn overlays(&self, doc: &mut Table, room: &mut Room, left: &mut Left) {
        tables(doc, "overlay", |table| {
            let mut traces = 0;
            rows(table, "traces", |trace| {
                let stays = self.own.channel(trace, "channel")
                    && !named(trace, "channel").is_some_and(|c| room.overlaid.contains(c));
                traces += usize::from(stays);
                stays
            });
            let comes = match (traces, room.overlays) {
                (..2, _) => Err(tr_mark!("fewer than two channels are left for them")),
                (_, 0) => Err(FULL),
                _ => {
                    room.overlays -= 1;
                    self.own.scale(table);
                    Ok(())
                }
            };
            left.unless(OVERLAY, comes)
        });
    }

    /// Leaves `doc` its persistence views, of which one over an annotation needs that to come along.
    pub fn persistences(&self, doc: &mut Table, room: &mut Room, left: &mut Left) {
        let mut ids = BTreeSet::new();
        tables(doc, "annotation", |table| {
            ids.extend(text(table, "id").map(str::to_owned));
            true
        });
        tables(doc, "persistence", |table| {
            let over = text(table, "span").and_then(|span| span.strip_prefix('@'));
            let there = over.is_none_or(|id| ids.contains(id) || self.hand.named(id));
            let comes = if !there {
                Err(UNNAMED)
            } else if room.views == 0 {
                Err(FULL)
            } else {
                self.persistence(table)
            };
            room.views -= usize::from(comes.is_ok());
            left.unless(VIEW, comes)
        });
    }

    fn persistence(&self, table: &mut Table) -> Result<(), &'static str> {
        if !self.hand.span(table) {
            return Err(tr_mark!("their span is outside the merged recording"));
        }
        let paint = table.get_mut("paint").and_then(Item::as_table_like_mut);
        if paint.is_some_and(|paint| !self.own.channel(paint, "channel"))
            || !self.anchor(table, "anchor")
        {
            return Err(tr_mark!("what they're taken around doesn't come along"));
        }
        let mut traces = 0;
        rows(table, "traces", |trace| {
            let stays = self.own.channel(trace, "channel") && self.anchor(trace, "anchor");
            traces += usize::from(stays);
            stays
        });
        if traces == 0 {
            return Err(NO_CHANNEL);
        }
        self.own.scale(table);
        Ok(())
    }

    /// Whether the anchor that `key` of `table` gives, if any, comes along, with its channel as the
    /// merge calls it.
    fn anchor(&self, table: &mut dyn TableLike, key: &str) -> bool {
        let Some(Ok(anchor)) = named(table, key).map(Anchor::parse) else {
            return true;
        };
        let now = match anchor {
            Anchor::Edge { channel, edge } => match self.own.names.get(&*channel) {
                Some(&name) => Anchor::Edge {
                    channel: name.to_owned(),
                    edge,
                },
                None => return false,
            },
            Anchor::Decoded { analysis, .. } => {
                return self.hand.analyses.iter().any(|a| a.id == analysis);
            }
            _ => return true,
        };
        let text = now.to_string();
        // A name that starts with `#` or `@` can't be told from the other anchors.
        let reads = Anchor::parse(&text).is_ok_and(|read| read == now);
        if named(table, key) != Some(&*text) {
            put(table, key, text.into());
        }
        reads
    }

    /// Leaves `doc`'s stored view its lists of what a reader of the recording knows, less what names a
    /// decoder that's left out. How it starts is the input's.
    pub fn view(&self, doc: &mut Table) {
        let Some(view) = doc.get_mut("view").and_then(Item::as_table_like_mut) else {
            return;
        };
        let keys: Vec<String> = view.iter().map(|(key, _)| key.to_owned()).collect();
        for key in keys.iter().filter(|key| !LISTS.contains(&&***key)) {
            view.remove(key);
        }
        let ids = ids(&self.hand.analyses);
        list(view, "hidden_decoders", |id| ids.contains(id));
        list(view, "expected_kinds", |kind| {
            (kind.split_once('/')).is_some_and(|(analysis, _)| ids.contains(analysis))
        });
        if view.is_empty() {
            doc.remove("view");
        }
    }
}

impl Own<'_> {
    /// Leaves `analyses` those that read only channels that the merge takes, and each other.
    fn reading(&self, analyses: &mut Vec<Analysis>) {
        loop {
            let (ids, before) = (ids(analyses), analyses.len());
            analyses.retain(|a| {
                a.inputs.values().all(|input| match input {
                    annotations::Input::Channel(name) => self.names.contains_key(&**name),
                    annotations::Input::Analysis { analysis } => ids.contains(analysis),
                })
            });
            if analyses.len() == before {
                break;
            }
        }
    }

    /// `table`'s channels as the merge calls them, less those it leaves out; or why it's on none.
    fn on(&self, table: &mut Table) -> Result<(), &'static str> {
        let channels = table.get("channels").and_then(Item::as_array);
        let own: Vec<&str> = channels
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let now: Vec<&str> = own
            .iter()
            .filter_map(|c| self.names.get(c))
            .copied()
            .collect();
        if now.is_empty() && !own.is_empty() {
            return Err(NO_CHANNEL);
        }
        if now != own {
            let now = Array::from_iter(now);
            put(table, "channels", now.into());
        }
        let measure = table.get_mut("measure").and_then(Item::as_table_like_mut);
        if measure.is_some_and(|measure| !self.channel(measure, "channel")) {
            table.remove("measure");
        }
        Ok(())
    }

    /// Whether the merge takes the channel that `key` of `table` names, if any, which then has the
    /// merge's name.
    fn channel(&self, table: &mut dyn TableLike, key: &str) -> bool {
        let Some(own) = named(table, key) else {
            return true;
        };
        let Some(&now) = self.names.get(own) else {
            return false;
        };
        if now != own {
            put(table, key, now.into());
        }
        true
    }

    /// Has `table`'s traces share a scale only where they still can: two or more that have values,
    /// which the merge gives one unit.
    fn scale(&self, table: &mut Table) {
        let mut units: Vec<&str> = Vec::new();
        rows(table, "traces", |trace| {
            units.extend(named(trace, "channel").and_then(|c| self.units.get(c).copied()));
            true
        });
        if units.len() < 2 {
            table.remove("scale");
        } else if text(table, "scale") == Some("shared") && units.iter().any(|u| *u != units[0]) {
            put(table, "scale", "own".into());
        }
    }
}

fn ids(analyses: &[Analysis]) -> BTreeSet<String> {
    analyses.iter().map(|a| a.id.clone()).collect()
}

/// As `text`, of an inline table too.
pub fn named<'a>(table: &'a dyn TableLike, key: &str) -> Option<&'a str> {
    table.get(key)?.as_str()
}

/// The places of `doc`'s tables `key` that a reader keeps, which `labels` reads from the file's text:
/// each is given its place for a label.
fn read_by(
    doc: &DocumentMut,
    key: &str,
    labels: impl Fn(&str) -> Vec<Option<String>>,
) -> BTreeSet<usize> {
    let mut doc = doc.clone();
    if !doc.contains_key(key) {
        return BTreeSet::new();
    }
    let mut at = 0..;
    tables(&mut doc, key, |table| {
        let at = at.next().unwrap_or_default();
        let label = table.get("label");
        // One that breaks a rule itself stays, and no number is read of it.
        let sound = label.is_none_or(|l| {
            (l.as_str()).is_some_and(|l| key == "decode" || l.len() <= LABEL_BYTES)
        });
        if sound {
            table.insert("label", value(at.to_string()));
        }
        true
    });
    let labels = labels(&doc.to_string());
    (labels.iter().flatten())
        .filter_map(|label| label.parse().ok())
        .collect()
}

/// `f` of each table of the list `key` of `table`, however it's written, and out of it with those
/// it's false for.
pub fn rows(table: &mut dyn TableLike, key: &str, mut f: impl FnMut(&mut dyn TableLike) -> bool) {
    match table.get_mut(key) {
        Some(Item::ArrayOfTables(list)) => {
            let stay: Vec<bool> = list.iter_mut().map(|t| f(t)).collect();
            for at in gone(&stay) {
                list.remove(at);
            }
        }
        Some(Item::Value(Value::Array(list))) => {
            let each = |v: &mut Value| v.as_inline_table_mut().is_none_or(|t| f(t));
            let stay: Vec<bool> = list.iter_mut().map(each).collect();
            for at in gone(&stay) {
                list.remove(at);
            }
        }
        _ => {}
    }
}

/// The places that `stay` is false at, from the last.
fn gone(stay: &[bool]) -> impl Iterator<Item = usize> {
    (0..stay.len()).rev().filter(|&at| !stay[at])
}

/// Leaves the list `key` of `table` the texts that `stays` holds of, and says how many went.
pub fn list(table: &mut dyn TableLike, key: &str, stays: impl Fn(&str) -> bool) -> usize {
    let Some(list) = table.get_mut(key).and_then(Item::as_array_mut) else {
        return 0;
    };
    let before = list.len();
    list.retain(|entry| entry.as_str().is_some_and(&stays));
    let (left, went) = (list.len(), before - list.len());
    if left == 0 {
        table.remove(key);
    }
    went
}
