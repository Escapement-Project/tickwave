//! A chain's checkpoint as a decode record holds it (FORMAT.md, "Checkpoints"): each analysis's
//! run, its store's open items and closed ones that end past the input taken, its recent ids and
//! its decoder's state as bytes; and back, every item held to its analysis's schema as the host
//! holds an operation to it.

use super::*;
use crate::output::{BitBytes, Cause, FieldId, LinkId, Need, Reason, Role, Value};
use crate::schema::MAX_SEQUENCES;
use crate::store::OpenState;
use escapement_tickwave_view::format::decode_record as rec;

const GAP: u16 = 0x1000;
const RECORDING_END: u16 = 0x2000;

fn encode(status: Status, cut: Option<Cut>) -> Option<u16> {
    let index = match status {
        Status::Complete => None,
        Status::Incomplete(c) => Some(c.0),
    };
    let tag = match cut {
        None => return index,
        // `item_data` refuses the last.
        Some(Cut::Gap | Cut::TooDense) => GAP,
        Some(Cut::RecordingEnd) => RECORDING_END,
    };
    Some(tag | index.map_or(0, |i| i + 1))
}

fn decode(value: Option<u16>, contract: Contract) -> Result<(Status, Option<Cut>), String> {
    let Some(raw) = value else {
        return Ok((Status::Complete, None));
    };
    if raw < crate::MAX_LIST as u16 {
        return Ok((Status::Incomplete(Cause(raw)), None));
    }
    let cut = match raw & 0xf000 {
        GAP => Cut::Gap,
        RECORDING_END => Cut::RecordingEnd,
        _ => return Err("unknown close tag".into()),
    };
    let payload = raw & 0xfff;
    if !contract.states_cuts() || payload > crate::MAX_LIST as u16 {
        return Err("unsupported cut or cause".into());
    }
    let status = payload
        .checked_sub(1)
        .map_or(Status::Complete, |i| Status::Incomplete(Cause(i)));
    Ok((status, Some(cut)))
}

fn none_below(t: Tick) -> Option<Tick> {
    (t != Tick::MIN).then_some(t)
}

fn broken<T>(why: impl Into<String>) -> Result<T, CheckpointError> {
    Err(CheckpointError::Broken(why.into()))
}

fn id_data(id: &Id) -> rec::Id {
    rec::Id {
        anchor: id.anchor,
        kind: id.kind.0,
        disc: id.disc,
    }
}

fn id_of(id: &rec::Id) -> Id {
    Id {
        anchor: id.anchor,
        kind: KindId(id.kind),
        disc: id.disc,
    }
}

fn value_data(v: &Value) -> rec::Value {
    match v {
        Value::Phase => rec::Value::Phase,
        &Value::Bool(b) => rec::Value::Flag(b),
        &Value::Word { value, bits } => rec::Value::Word { bits, value },
        &Value::Name(n) => rec::Value::Name(n),
        Value::Text(t) => rec::Value::Text(t.clone()),
        Value::Bits { bytes, bits } => rec::Value::Bits {
            bits: *bits,
            bytes: bytes.to_vec(),
        },
        &Value::Unknown { reason, needs } => rec::Value::Unknown {
            reason: reason.0,
            need: needs.map(|n| n.0),
        },
    }
}

fn value_of(v: &rec::Value) -> Value {
    match v {
        rec::Value::Phase => Value::Phase,
        &rec::Value::Flag(b) => Value::Bool(b),
        &rec::Value::Word { bits, value } => Value::Word { value, bits },
        &rec::Value::Name(n) => Value::Name(n),
        rec::Value::Text(t) => Value::Text(t.clone()),
        rec::Value::Bits { bits, bytes } => Value::Bits {
            bytes: BitBytes::from(&bytes[..]),
            bits: *bits,
        },
        &rec::Value::Unknown { reason, need } => Value::Unknown {
            reason: Reason(reason),
            needs: need.map(Need),
        },
    }
}

/// Item `item` as a record holds it, open with `open`'s bookkeeping, its kind declaring `seqs`
/// sequences. Refused where it was cut as too dense, which a record has no code for.
pub(crate) fn item_data(
    item: &Item,
    open: Option<OpenState>,
    seqs: usize,
) -> Result<rec::Item, CheckpointError> {
    let state = match (item.end, open) {
        _ if item.cut == Some(Cut::TooDense) => {
            return broken("an item cut as too dense, which a record can't say");
        }
        (Some(end), _) => rec::ItemState::Closed {
            end,
            cause: encode(item.status.unwrap_or(Status::Complete), item.cut),
        },
        (None, Some((latest, next))) => rec::ItemState::Open {
            latest,
            elements: next[..seqs.min(MAX_SEQUENCES)].to_vec(),
        },
        (None, None) => rec::ItemState::Open {
            latest: item.start,
            elements: vec![0; seqs.min(MAX_SEQUENCES)],
        },
    };
    Ok(rec::Item {
        id: id_data(&item.id),
        start: item.start,
        parent: item.parent.as_ref().map(id_data),
        state,
        fields: (item.fields.iter())
            .map(|f| rec::Field {
                field: f.field.0,
                value: value_data(&f.value),
                span: f.span.map(|s| (s.start, s.end)),
                driver: f.driver.map(|r| r.0),
            })
            .collect(),
        links: (item.links.iter())
            .map(|(l, r)| {
                let (upstream, id) = match r {
                    Ref::Own(id) => (false, id),
                    Ref::Upstream(id) => (true, id),
                };
                rec::Link {
                    link: l.0,
                    upstream,
                    id: id_data(id),
                }
            })
            .collect(),
    })
}

impl Host {
    /// Wire analysis `root` and every analysis that reads it, near or far, in the order of the
    /// analyses: a checkpoint's as data.
    fn in_order(&self, root: usize) -> Vec<usize> {
        let mut chain = self.below(root);
        chain.sort_unstable();
        chain
    }

    /// Item `it` of analysis `x`, held to the analysis's schema as the host holds the operations
    /// that would make it: its kind, parent, fields and their values, links and cause. An open one
    /// comes with its bookkeeping, a count of elements for each sequence its kind declares.
    fn item_of(&self, x: usize, it: &rec::Item) -> Result<(Item, Option<OpenState>), String> {
        let an = &self.analyses[x];
        let schema = &an.def.schema;
        let id = id_of(&it.id);
        let parent = it.parent.as_ref().map(id_of);
        let kind = schema.kind(id.kind).ok_or_else(|| {
            format!(
                "an item of kind {}, which its schema doesn't declare",
                id.kind.0
            )
        })?;
        if it.fields.len() > crate::MAX_FIELDS || it.links.len() > crate::MAX_LINKS {
            return Err("an item past the fields or links it holds".into());
        }
        let mut ops = vec![Op::Open {
            id,
            parent,
            start: it.start,
        }];
        let mut fields = Vec::with_capacity(it.fields.len());
        for f in &it.fields {
            let field = Field {
                field: FieldId(f.field),
                value: value_of(&f.value),
                span: f.span.map(|(start, end)| Span { start, end }),
                driver: f.driver.map(Role),
            };
            ops.push(Op::Set {
                id,
                field: field.field,
                value: field.value.clone(),
                span: field.span,
                driver: field.driver,
            });
            fields.push(field);
        }
        let links: Vec<(LinkId, Ref)> = (it.links.iter())
            .map(|l| {
                let other = match l.upstream {
                    false => Ref::Own(id_of(&l.id)),
                    true => Ref::Upstream(id_of(&l.id)),
                };
                (LinkId(l.link), other)
            })
            .collect();
        ops.extend(
            links
                .iter()
                .map(|&(link, other)| Op::Link { id, link, other }),
        );
        let (end, status, cut, open) = match &it.state {
            rec::ItemState::Closed { end, cause } => {
                let (status, cut) = decode(*cause, an.def.contract)?;
                ops.push(Op::Close {
                    cut,
                    id,
                    end: *end,
                    status,
                });
                (Some(*end), Some(status), cut, None)
            }
            rec::ItemState::Open { latest, elements } => {
                if elements.len() != kind.sequences.len() {
                    return Err(
                        "an open item's counts not of each sequence its kind declares".into(),
                    );
                }
                let mut next = [0u32; MAX_SEQUENCES];
                next[..elements.len()].copy_from_slice(elements);
                (None, None, None, Some((*latest, next)))
            }
        };
        for op in &ops {
            schema
                .check(&an.resolved, op)
                .map_err(|m| format!("an item its schema refuses: {m}"))?;
        }
        // The store's own checks of a value, a span and an end, on a store of its own.
        let mut scratch = Store::default();
        let lone: Vec<Op> = ops
            .into_iter()
            .map(|op| match op {
                Op::Open { id, start, .. } => Op::Open {
                    id,
                    parent: None,
                    start,
                },
                op => op,
            })
            .collect();
        scratch
            .apply_batch(&lone, usize::MAX)
            .map_err(|(_, why)| format!("an item breaks its lifecycle: {why}"))?;
        let item = Item {
            id,
            parent,
            start: it.start,
            end,
            status,
            cut,
            fields,
            seqs: vec![],
            links,
        };
        Ok((item, open))
    }

    /// Analysis `a`'s items as a decode record's summaries give them, each held to its schema.
    pub fn summaries_from_data(
        &self,
        a: AnalysisId,
        items: &[rec::Item],
    ) -> Result<Vec<Item>, CheckpointError> {
        let x = a.index();
        let mut out = Vec::with_capacity(items.len());
        for it in items {
            let (item, open) = self.item_of(x, it).map_err(CheckpointError::Broken)?;
            if open.is_some() {
                return broken("a summary item still open");
            }
            let summary =
                (self.analyses[x].def.schema.kind(item.id.kind)).is_some_and(|k| k.summary);
            if !summary {
                return broken("a summary item of a kind that isn't a summary kind");
            }
            out.push(item);
        }
        Ok(out)
    }

    /// Wire analysis `a`'s chain as a decode record keeps a checkpoint of it: each analysis's
    /// run, the items open and those closed that end past the input taken, the recent ids, and
    /// its decoder's state as bytes. Taken between turns where the chain is quiet, as a
    /// checkpoint kept in memory is; a decoder that writes no state there has none. Returns the
    /// input the wire analysis had taken, the observations that was, and the checkpoint.
    pub fn checkpoint_data(
        &self,
        a: AnalysisId,
    ) -> Result<(Tick, u64, rec::Checkpoint), CheckpointError> {
        let root = self.root(a)?;
        let consumed = self.analyses[root].run.consumed;
        let mut states = vec![];
        for x in self.in_order(root) {
            let an = &self.analyses[x];
            let r = &an.run;
            if r.out {
                return Err(CheckpointError::Unsupported(an.name.clone()));
            }
            if x != root && (!r.inbox.is_empty() || r.more) {
                return Err(CheckpointError::NotQuiet(an.name.clone()));
            }
            let mut decoder = vec![];
            if let Some(carried) = Carried::of(&*r.decoder) {
                if r.stopped.is_some() {
                    return Err(CheckpointError::Unsupported(an.name.clone()));
                }
                decoder = carried.bytes().map_err(|why| CheckpointError::State {
                    analysis: an.name.clone(),
                    why,
                })?;
            } else if !r.decoder.write_state(&mut decoder) {
                return Err(CheckpointError::Unsupported(an.name.clone()));
            }
            let schema = &an.def.schema;
            let items = (r.store.items().values())
                .filter(|i| i.end.is_none_or(|e| e > consumed))
                .map(|i| {
                    let seqs = schema.kind(i.id.kind).map_or(0, |k| k.sequences.len());
                    item_data(i, r.store.open_state(&i.id), seqs)
                })
                .collect::<Result<_, _>>()?;
            let floor = (r.frontier, Id::new(KindId(0), Tick::MIN));
            let recent = match r.on_contract {
                // One still open is among the items.
                true => (r.seen.ids().iter())
                    .filter(|id| r.store.open_state(id).is_none())
                    .map(id_data)
                    .collect(),
                false => r.recent.range(floor..).map(|(_, id)| id_data(id)).collect(),
            };
            states.push(rec::State {
                run: rec::Run {
                    frontier: none_below(r.frontier),
                    settled: none_below(r.settled),
                    input: none_below(r.input),
                    finished: r.finished,
                    lost: r.lost.iter().map(|s| (s.start, s.end)).collect(),
                    lost_end: none_below(r.lost_end),
                    lost_total: r.lost_total,
                    lost_input: none_below(r.lost_input),
                },
                items,
                recent,
                decoder,
            });
        }
        let r = &self.analyses[root].run;
        Ok((r.consumed, r.observed, rec::Checkpoint { analyses: states }))
    }

    /// The checkpoint of wire analysis `a`'s chain that `data` holds, as `checkpoint_data` took
    /// it once the wire analysis had taken its input to `consumed`, `observed` observations: each
    /// item held to its schema and to the checkpoint's rules, the stores and what the host
    /// assembles rebuilt from the open items, and each decoder made by its restorer
    /// (`set_restorer`) from its state. A checkpoint that breaks a rule, or whose state a decoder
    /// refuses, is refused whole.
    pub fn checkpoint_from_data(
        &self,
        a: AnalysisId,
        consumed: Tick,
        observed: u64,
        data: &rec::Checkpoint,
    ) -> Result<Checkpoint, CheckpointError> {
        let root = self.root(a)?;
        let order = self.in_order(root);
        if data.analyses.len() != order.len() {
            return broken("a checkpoint of another number of analyses than the chain");
        }
        let mut snaps = Vec::with_capacity(order.len());
        for (&x, s) in order.iter().zip(&data.analyses) {
            let an = &self.analyses[x];
            let mut items = Vec::with_capacity(s.items.len());
            for it in &s.items {
                items.push(self.item_of(x, it).map_err(CheckpointError::Broken)?);
            }
            let open: HashSet<Id> = (items.iter())
                .filter(|(_, o)| o.is_some())
                .map(|(i, _)| i.id)
                .collect();
            if open.len() > an.def.schema.open_at_most {
                return broken("more items open than the schema allows");
            }
            for (i, o) in &items {
                if o.is_some() && i.parent.is_some_and(|p| !open.contains(&p)) {
                    return broken("an open item whose parent isn't an open item");
                }
                if i.end.is_some_and(|e| e <= consumed) {
                    return broken("a closed item that ends at or before the input taken");
                }
            }
            if s.recent.len() > self.options.recent_at_most
                || s.run.lost.len() > self.options.recent_at_most
            {
                return broken("more recent ids or losses than the host holds");
            }
            let restorer = (an.restorer.as_ref())
                .ok_or_else(|| CheckpointError::Unsupported(an.name.clone()))?;
            let decoder = restorer(&an.bound, &s.decoder)
                .map_err(|e| CheckpointError::Broken(format!("{}: {e}", an.name)))?;
            // What a completed input reads of this analysis's open items, assembled.
            let assemble: HashSet<KindId> = (an.downstream.iter())
                .filter_map(|&d| match &self.analyses[d].input {
                    Input::Upstream { sub, .. } if sub.mode == Mode::Completed => {
                        Some(sub.kinds.iter().copied())
                    }
                    _ => None,
                })
                .flatten()
                .collect();
            let mut assembling = HashMap::default();
            for (i, o) in &items {
                let Some((_, next)) = o else {
                    continue;
                };
                if !assemble.contains(&i.id.kind) {
                    continue;
                }
                let lengths = (next.iter().enumerate())
                    .filter(|&(_, &n)| n > 0)
                    .map(|(k, &n)| (SeqId(k as u16), n))
                    .collect();
                let c = Completed {
                    id: i.id,
                    parent: i.parent,
                    start: i.start,
                    end: i.start,
                    status: Status::Complete,
                    cut: None,
                    fields: i.fields.clone(),
                    links: i.links.clone(),
                    lengths,
                };
                assembling.insert(i.id, c);
            }
            let wire = x == root;
            // The bytes say too where the wire's input is read on from. Before any was, `consumed`
            // is `Tick::MIN`.
            let taken = Carried::of(&*decoder).and_then(Carried::taken);
            if taken.is_some_and(|t| t != consumed && consumed != Tick::MIN) {
                return broken("a decoder that took its input to elsewhere");
            }
            let recent = || s.recent.iter().map(id_of);
            let mut seen = Seen::default();
            if Carried::of(&*decoder).is_some() {
                for id in recent().chain(open.iter().copied()) {
                    if !seen.see(id) {
                        return broken("an id twice");
                    }
                }
            }
            snaps.push(Snapshot {
                analysis: x,
                taken: RunId {
                    analysis: AnalysisId(x as u16),
                    generation: 0,
                },
                decoder,
                store: Store::restored(items, vec![]),
                inbox: VecDeque::new(),
                assembling,
                recent: recent().map(|id| (id.anchor, id)).collect(),
                seen,
                stopped: None,
                left_open: vec![],
                left_open_total: 0,
                local: None,
                frontier: s.run.frontier.unwrap_or(Tick::MIN),
                settled: s.run.settled.unwrap_or(Tick::MIN),
                input: s.run.input.unwrap_or(Tick::MIN),
                consumed: if wire { consumed } else { Tick::MIN },
                observed: if wire { observed } else { 0 },
                finished: s.run.finished,
                lost: (s.run.lost.iter())
                    .map(|&(start, end)| Span { start, end })
                    .collect(),
                lost_end: s.run.lost_end.unwrap_or(Tick::MIN),
                lost_total: s.run.lost_total,
                lost_input: s.run.lost_input.unwrap_or(Tick::MIN),
            });
        }
        // A checkpoint in memory holds its runs as `below` orders them.
        let below = self.below(root);
        snaps.sort_by_key(|s| below.iter().position(|&x| x == s.analysis));
        Ok(Checkpoint {
            runs: snaps.iter().map(|s| s.taken).collect(),
            consumed,
            observed,
            chain: self.chain(root),
            snaps,
        })
    }
}

#[test]
fn only_declared_close_encodings_round_trip() {
    let old = Contract { major: 1, minor: 1 };
    for cut in [None, Some(Cut::Gap), Some(Cut::RecordingEnd)] {
        for status in
            std::iter::once(Status::Complete).chain((0..256).map(|i| Status::Incomplete(Cause(i))))
        {
            let code = encode(status, cut);
            assert_eq!(decode(code, CONTRACT), Ok((status, cut)));
            assert_eq!(decode(code, old).is_ok(), cut.is_none());
        }
    }
    for raw in 0..=u16::MAX {
        assert_eq!(
            decode(Some(raw), CONTRACT).is_ok(),
            matches!(raw,0..=255|0x1000..=0x1100|0x2000..=0x2100),
            "{raw:x}"
        );
    }
}
