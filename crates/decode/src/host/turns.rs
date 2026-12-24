//! For a decoder that takes turns, stacked on one that doesn't: a batch of items as operations.

use crate::{
    contract::{Batch, ItemRec},
    output::{MAX_CHUNK, Op, Out},
    schema::Schema,
    store::{cut_of, element, value},
};

/// `b`'s items as the operations that make them, an item's own before those of the parts built
/// inside it, and its close after them.
pub(super) fn ops(b: &Batch, s: &Schema) -> Vec<Op> {
    let items = &b.items;
    // The parts built inside an item come right before it, and theirs before them. By item: where
    // the first of all those is, and which item has this one as its first part.
    let mut from: Vec<usize> = Vec::with_capacity(items.len());
    let mut holds: Vec<Option<usize>> = vec![None; items.len()];
    for (k, r) in items.iter().enumerate() {
        let (mut first, mut part) = (k, None);
        while first > 0 && items[first - 1].inside && items[first - 1].parent == Some(r.id) {
            part = Some(first - 1);
            first = from[first - 1];
        }
        if let Some(p) = part {
            holds[p] = Some(k);
        }
        from.push(first);
    }
    let mut out = Out {
        hint: 2 * items.len() + b.fields.len() + b.seqs.len() + b.links.len(),
        ..Out::default()
    };
    let mut heads: Vec<usize> = vec![];
    for (k, r) in items.iter().enumerate() {
        // Those that begin here: this one where it has no parts, and each it is the first part of.
        if from[k] == k {
            heads.extend(std::iter::successors(Some(k), |&h| holds[h]));
            for h in heads.drain(..).rev() {
                head(b, s, &items[h], &mut out);
            }
        }
        if let Some((end, status, cut)) = r.closes {
            out.close_with(r.id, end, status, cut.map(cut_of));
        }
    }
    out.ops
}

/// All of `r` but its close.
fn head(b: &Batch, s: &Schema, r: &ItemRec, out: &mut Out) {
    if r.opens {
        out.open(r.id, r.parent, r.start);
    }
    let Some(kind) = s.kind(r.id.kind) else {
        return;
    };
    for f in r.fields.of(&b.fields) {
        let value = value(b.value(f.value), kind, f.field);
        match f.span {
            Some(span) => out.part(r.id, f.field, value, span, f.driver),
            None => out.set(r.id, f.field, value),
        }
    }
    for q in r.seqs.of(&b.seqs) {
        let chunks = q.elements.of(&b.elements).chunks(MAX_CHUNK);
        for (offset, chunk) in (q.offset..).step_by(MAX_CHUNK).zip(chunks) {
            out.ops.push(Op::Extend {
                id: r.id,
                seq: q.seq,
                offset,
                elements: chunk.iter().map(element).collect(),
            });
        }
    }
    for &(link, to) in r.links.of(&b.links) {
        out.link(r.id, link, to);
    }
}
