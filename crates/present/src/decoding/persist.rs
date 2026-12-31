//! What a persistence view's fold takes from the decode (ANNOTATIONS.md, "Persistence"): a table's
//! decoded anchors and decoded paint, walked over its span (`Running::walk_span`), and its span
//! where `@<id>` names an alias of a decoded item. A host that binds the decoders holds a `Feed`
//! beside its `Running` and hands the fold each `Given` it makes: the decode worker as its steps
//! go, render running both to the end.

use std::ops::Range;
use std::sync::Arc;

use super::Running;
use super::cite::Cited;
use super::walk::Walked;
use escapement_tickwave_decode::KindId;
use escapement_tickwave_view::persistence::{
    Anchor, Given, PaintFrom, PaintSpan, Persistence, SpanOf, unbound_analysis_words,
    undeclared_kind_words, undeclared_role_words,
};
use escapement_tickwave_words::tr;

/// A decoded anchor's place among the table's anchors, and the lane and kind the walk looks for.
type Looked = (usize, (usize, KindId));

/// Where the walk of the decoded items stands.
#[derive(Debug)]
enum Walk {
    /// The table needs none.
    Unneeded,
    /// Waiting for the first feed, or for the span it resolves.
    Waiting,
    Walking(Vec<Looked>),
    Done,
}

/// A table's decoded occurrences and paint, fed to its fold a `Given` at a time.
#[derive(Debug)]
pub struct Feed {
    table: Persistence,
    /// The role names the sidecar declares, which a paint filter's role may be.
    roles: Vec<String>,
    walk: Walk,
    span: Option<Range<i64>>,
    refused: Option<String>,
    failed: Option<String>,
    said: Option<String>,
    spans: Arc<[(i64, i64)]>,
}

impl Feed {
    /// The feed of `table`'s fold, the span its occurrences come from given where the host knows
    /// it, `roles` the role names its sidecar declares. It walks the decode where the table has an
    /// anchor of decoded items or a paint filter, and, where `span` is None and the table's span
    /// names an id, resolves it among the decode's aliases of decoded items.
    pub fn new(table: &Persistence, span: Option<Range<i64>>, roles: Vec<String>) -> Self {
        let decoded = (table.anchors().iter()).any(|a| matches!(a, Anchor::Decoded { .. }));
        Self {
            table: table.clone(),
            roles,
            walk: match decoded || table.paint().is_some() {
                true => Walk::Waiting,
                false => Walk::Unneeded,
            },
            span,
            refused: None,
            failed: None,
            said: None,
            spans: Arc::default(),
        }
    }

    /// What the decode `r` has given the fold since the last call, starting the walk on the first
    /// once the span is known: the span an alias resolves to, the walk's occurrences and paint
    /// with how far they reach, and once it ends or fails, that nothing more comes. None where it
    /// has nothing to give.
    pub fn feed(&mut self, r: &mut Running) -> Option<Given> {
        if self.refused.is_some() || matches!(self.walk, Walk::Done) {
            return None;
        }
        self.said = match (r.record_line_plainly(), r.record_line()) {
            (Some(said), Some(_)) => Some(said),
            _ => None,
        };
        let out = self.resolve(r);
        let span = self.span.clone()?;
        let more = match std::mem::replace(&mut self.walk, Walk::Done) {
            Walk::Unneeded => {
                self.walk = Walk::Unneeded;
                None
            }
            Walk::Done => None,
            Walk::Waiting => match self.kinds(r) {
                Err(why) => {
                    self.refused = Some(why);
                    None
                }
                Ok(looked) => {
                    let channel = (self.table.paint())
                        .and_then(|(c, _)| r.recording.channels().get(c))
                        .map(|c| c.name.clone());
                    let kinds: Vec<(usize, KindId)> = looked.iter().map(|&(_, k)| k).collect();
                    match r.walk_span(span, &kinds, channel.as_deref()) {
                        Ok(()) => {
                            self.walk = Walk::Walking(looked);
                            None
                        }
                        Err(why) => {
                            self.failed = Some(why);
                            Some(ended())
                        }
                    }
                }
            },
            Walk::Walking(looked) => match r.walked() {
                None => {
                    self.failed = Some(tr!("a chain it walked was decoded again").into());
                    Some(ended())
                }
                Some(mut w) => {
                    let done = w.done;
                    self.measure(&mut w, &looked);
                    self.failed = self.failed.take().or_else(|| w.failed.clone());
                    let given = given_of(w, &looked);
                    if !done {
                        self.walk = Walk::Walking(looked);
                    }
                    Some(given)
                }
            },
        };
        match (out, more) {
            (Some(mut a), Some(b)) => {
                // As the two given one after the other: the fold takes a span once, and the
                // furthest through.
                a.occurrences = b.occurrences;
                a.paint = b.paint;
                a.through = a.through.max(b.through);
                a.done = b.done;
                Some(a)
            }
            (a, b) => a.or(b),
        }
    }

    /// Finds the span an alias names, where the table's does and it isn't known yet, and gives it.
    /// Refuses one that resolves to no item.
    fn resolve(&mut self, r: &Running) -> Option<Given> {
        let (None, Some(SpanOf::Annotation { id })) = (&self.span, self.table.span()) else {
            return None;
        };
        match r.cites.iter().find(|c| c.alias.id == *id).map(|c| &c.state) {
            Some(Cited::Current { marker, .. }) => {
                let (a, end) = (marker.start, marker.end);
                let span = a..end.unwrap_or(a).max(a + 1);
                self.span = Some(span.clone());
                let mut given = Given::default();
                given.span = Some(span);
                given.through = i64::MIN;
                return Some(given);
            }
            Some(Cited::Pending(_)) => {}
            Some(Cited::Missing(why)) => self.refused = Some(format!("span names {id:?}: {why}")),
            None => self.refused = Some(format!("span names no annotation {id:?}")),
        }
        None
    }

    /// The span its occurrences come from, once known: the one it was given, or the one an alias
    /// resolved to.
    pub fn span(&self) -> Option<Range<i64>> {
        self.span.clone()
    }

    /// Why the fold can't go on, in the words `annotations check --decode` gives: the span names
    /// an alias that resolves to no item, or none at all, or an anchor or the paint filter names
    /// what no analysis bound declares.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// Why the walk failed, where it did: the fold goes on with what it found before.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// The decode's line on its record, in plain words, as the last feed found it: what the key
    /// says the fold waits for.
    pub fn said(&self) -> Option<&str> {
        self.said.as_deref()
    }

    /// The first occurrences the walk found of the table's own anchor, where that is a decoded
    /// kind, each its start and how long it lasts: what `persistence::Usual::of` takes.
    pub fn spans(&self) -> &Arc<[(i64, i64)]> {
        &self.spans
    }

    /// Takes the spans `w` hands over of the table's own anchor, which comes first of its anchors.
    fn measure(&mut self, w: &mut Walked, looked: &[Looked]) {
        let own = |&(i, _): &(usize, _)| looked.get(i).is_some_and(|&(anchor, _)| anchor == 0);
        if let Some((_, spans)) = w.spans.drain(..).find(own) {
            self.spans = self.spans.iter().copied().chain(spans).collect();
        }
    }

    /// The decoded anchors' kinds as the walk looks for them; Err, in `annotations check
    /// --decode`'s words, for a kind its decoder doesn't declare or a paint role neither the
    /// sidecar nor a decoder declares.
    fn kinds(&self, r: &Running) -> Result<Vec<Looked>, String> {
        let mut out = Vec::new();
        for (a, anchor) in self.table.anchors().iter().enumerate() {
            let Anchor::Decoded { analysis, kind } = anchor else {
                continue;
            };
            let lanes = &r.lanes;
            let Some(k) = (0..lanes.len()).find(|&k| r.host.name(lanes[k].id) == analysis) else {
                return Err(unbound_analysis_words(analysis, kind));
            };
            let Some(id) = lanes[k].schema.kind_id(kind) else {
                let decoder = &r.host.definition(lanes[k].id).name;
                return Err(undeclared_kind_words(analysis, kind, decoder));
            };
            out.push((a, (k, id)));
        }
        if let Some((_, role)) = self.table.paint() {
            let declared = self.roles.iter().any(|r| r == role);
            let decoded = (r.lanes.iter()).any(|l| l.schema.roles.iter().any(|n| n == role));
            if !declared && !decoded {
                return Err(undeclared_role_words(role));
            }
        }
        Ok(out)
    }
}

/// That nothing more comes from the walk.
fn ended() -> Given {
    let mut given = Given::default();
    given.done = true;
    given
}

/// What the walk found, as the fold takes it: each kind's starts under its anchor's place, and each
/// stretch driven on the channel as a decoded item's paint.
fn given_of(w: Walked, looked: &[Looked]) -> Given {
    let mut given = Given::default();
    given.occurrences = (w.starts.into_iter())
        .filter_map(|(i, starts)| Some((looked.get(i)?.0, starts)))
        .collect();
    given.paint = (w.paint.into_iter())
        .map(|(analysis, span, role)| PaintSpan {
            span,
            role,
            from: PaintFrom::Decoded { analysis },
        })
        .collect();
    (given.through, given.done) = (w.through, w.done);
    given
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;
    use crate::decoding::DecodeOptions;
    use crate::decoding::walk::tests::{bound, opened, swd};
    use escapement_tickwave_decode::Setting;
    use escapement_tickwave_view::Recording;
    use escapement_tickwave_view::persistence::{
        Budget, Fold, Grid, Progress, RowGrid, annotation_given,
    };

    /// Transfer `j`'s bits start at this tick (`swd`).
    fn at(j: i64) -> i64 {
        280 + 192 * j
    }

    /// The one table `body` declares, over `swd(40)`.
    fn table(body: &str) -> (std::sync::Arc<Recording>, Persistence) {
        let rec = opened(swd(40), Some(body));
        let p = rec.persistences().unwrap().remove(0);
        (rec, p)
    }

    /// A fold of `p` into a grid of one row of 3 over 8 columns, given the sidecar's part whole.
    fn fold_of(rec: &Recording, p: &Persistence, span: Range<i64>) -> Fold {
        let grid = Grid::new(-4..4, 8, vec![RowGrid::new(0, 3, vec![])]);
        let mut fold = Fold::new(p, grid).unwrap();
        let mut sidecar = annotation_given(rec, p, span).unwrap();
        (sidecar.done, sidecar.through) = (false, i64::MIN);
        fold.give(sidecar);
        fold
    }

    /// Steps `r`, feeding `fold` what `feed` gives and folding it, until the feed says nothing
    /// more comes or refuses.
    fn fed_to_end(r: &mut Running, feed: &mut Feed, fold: &mut Fold, rec: &Recording) {
        let cancel = AtomicBool::new(false);
        let mut idle = 0;
        loop {
            let given = feed.feed(r);
            let done = given.as_ref().is_some_and(|g| g.done);
            if let Some(g) = given {
                fold.give(g);
            }
            while let Progress::Folded(_) = fold
                .step(rec, Budget::occurrences(1 << 16), &cancel)
                .unwrap()
            {}
            if done || feed.refused().is_some() {
                return;
            }
            let more = r.host.step().unwrap() | r.after_step();
            idle = if more { 0 } else { idle + 1 };
            assert!(idle < 3, "the feed stopped short of its end");
        }
    }

    /// The walk test's fold through the walk (walk.rs, `a_decoded_kinds_starts_and_paint_fold_
    /// through_the_walk`), fed by a `Feed`: each transfer's start, kept where the probe paints
    /// SWDIO. `a` paints it the target's over transfers 10 to 20 and `b`, later, the probe's
    /// again over 15 to 17, so 32 of the 40 fold.
    #[test]
    fn a_feed_folds_a_decoded_anchor_and_its_paint_as_the_walk_gives_them() {
        let body = format!(
            "[[role]]\nname = \"probe\"\n\n[[role]]\nname = \"target\"\n\n\
             [[annotation]]\nid = \"a\"\nstart = {}\nend = {}\nchannels = [\"SWDIO\"]\n\
             paint = \"target\"\n\n\
             [[annotation]]\nid = \"b\"\nstart = {}\nend = {}\nchannels = [\"SWDIO\"]\n\
             paint = \"probe\"\n\n\
             [[persistence]]\nid = \"t\"\nanchor = \"wire/transfer\"\naround = \"-100ns..100ns\"\n\
             paint = {{ channel = \"SWDIO\", role = \"probe\" }}\n\
             traces = [{{ channel = \"SWCLK\" }}]\n",
            at(10) - 20,
            at(20) + 40,
            at(15) - 20,
            at(17) + 40,
        );
        let (rec, p) = table(&body);
        let span = 0..rec.length();
        let mut fold = fold_of(&rec, &p, span.clone());
        let mut r = bound(&rec, &DecodeOptions::default());
        let roles = vec!["probe".to_owned(), "target".to_owned()];
        let mut feed = Feed::new(&p, Some(span.clone()), roles);
        assert_eq!(feed.said(), None, "nothing said before the first feed");
        assert_eq!(feed.feed(&mut r), None, "the first feed starts the walk");
        // No decode record: the pass decodes from the start, as the key's waiting words say.
        let said = feed.said().unwrap_or_default();
        assert!(
            said.starts_with("Decoding from the start, 0 %, as "),
            "{said}"
        );
        fed_to_end(&mut r, &mut feed, &mut fold, &rec);
        assert_eq!((feed.refused(), feed.failed()), (None, None));
        assert_eq!(feed.span(), Some(span));
        let cancel = AtomicBool::new(false);
        assert_eq!(
            fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
            Progress::Complete
        );
        assert_eq!(fold.folded(0), 32);
        // Painted or not, each says how long one lasts: 46 bits of 4 ticks.
        let spans: Vec<(i64, i64)> = (0..40).map(|j| (at(j), 184)).collect();
        assert_eq!(**feed.spans(), spans);
    }

    /// An anchor whose analysis the decode doesn't bind (the sidecar's `wired`, left out of the
    /// recipe bound), a kind its decoder doesn't declare, and a paint role nobody declares: the
    /// first feed refuses, in the check's words, and gives nothing.
    #[test]
    fn a_feed_refuses_what_no_bound_analysis_declares_in_the_checks_words() {
        let anchor = |a: &str| {
            format!(
                "[[decode]]\nid = \"wired\"\ndecoder = \"swd\"\nversion = 1\n\
                 inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n\n\
                 [[persistence]]\nid = \"t\"\nanchor = \"{a}\"\naround = \"-100ns..100ns\"\n\
                 traces = [{{ channel = \"SWCLK\" }}]\n"
            )
        };
        let painted = "[[persistence]]\nid = \"t\"\nanchor = \"SWCLK:rise\"\naround = \"-100ns..100ns\"\n\
                       paint = { channel = \"SWDIO\", role = \"nobody\" }\ntraces = [{ channel = \"SWCLK\" }]\n";
        for (body, words) in [
            (
                anchor("wired/transfer"),
                unbound_analysis_words("wired", "transfer"),
            ),
            (
                anchor("wire/transfr"),
                undeclared_kind_words("wire", "transfr", "swd"),
            ),
            (painted.to_owned(), undeclared_role_words("nobody")),
        ] {
            let (rec, p) = table(&body);
            let mut r = bound(&rec, &DecodeOptions::default());
            let mut feed = Feed::new(&p, Some(0..rec.length()), vec![]);
            assert_eq!(feed.feed(&mut r), None, "{body}");
            assert_eq!(feed.refused(), Some(words.as_str()));
            assert_eq!(feed.feed(&mut r), None, "a refused feed gives nothing more");
        }
    }

    /// A span `@read` where `read` is an alias of transfer 12, cited by the SWCLK rise in its
    /// first bit, two ticks in: the feed resolves it once the decode has found the item, and a
    /// fold over it takes the SWCLK rises inside the transfer alone. An alias of a tick no
    /// transfer is cited by refuses, and so does a hand-written annotation's id, which its host
    /// resolves.
    #[test]
    fn a_feed_resolves_a_span_an_alias_names_from_the_decode() {
        let body = |tick: i64| {
            format!(
                "[[annotation]]\nid = \"read\"\nref = \"wire/transfer/{tick}\"\n\n\
                 [[persistence]]\nid = \"t\"\nanchor = \"SWCLK:rise\"\n\
                 around = \"-100ns..100ns\"\nspan = \"@read\"\ntraces = [{{ channel = \"SWCLK\" }}]\n"
            )
        };
        let (rec, p) = table(&body(at(12) + 2));
        let mut r = bound(&rec, &DecodeOptions::default());
        let mut feed = Feed::new(&p, None, vec![]);
        // Nothing from the sidecar: the span is the feed's to give.
        let grid = Grid::new(-4..4, 8, vec![RowGrid::new(0, 3, vec![])]);
        let mut fold = Fold::new(&p, grid).unwrap();
        let mut idle = 0;
        while feed.span().is_none() && feed.refused().is_none() {
            if let Some(g) = feed.feed(&mut r) {
                fold.give(g);
            }
            let more = r.host.step().unwrap() | r.after_step();
            idle = if more { 0 } else { idle + 1 };
            assert!(idle < 3, "the alias never resolved");
        }
        assert_eq!(feed.refused(), None);
        // A read: 8 bits of request, a turnaround and 3 of acknowledge, 32 of data, its parity
        // and a turnaround, 46 bits of 4 ticks, from its first; the 2 idle bits after it aren't
        // the item's.
        let span = feed.span().unwrap();
        assert_eq!(span, at(12)..at(12) + 46 * 4);
        let cancel = AtomicBool::new(false);
        while let Progress::Folded(_) = fold
            .step(&rec, Budget::occurrences(1 << 16), &cancel)
            .unwrap()
        {}
        assert_eq!(
            fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
            Progress::Complete
        );
        // SWCLK rises every 4 ticks, two into each bit from tick 8: 46 in the item.
        let rises = (span.start..span.end).filter(|t| (t - 10) % 4 == 0).count() as u64;
        assert_eq!(fold.folded(0), rises);

        let (rec, p) = table(&body(at(12) + 1));
        let mut r = bound(&rec, &DecodeOptions::default());
        let mut feed = Feed::new(&p, None, vec![]);
        let mut idle = 0;
        while feed.refused().is_none() {
            assert_eq!(feed.feed(&mut r), None);
            let more = r.host.step().unwrap() | r.after_step();
            idle = if more { 0 } else { idle + 1 };
            assert!(idle < 3, "the alias neither resolved nor failed");
        }
        assert!(feed.refused().unwrap().starts_with("span names \"read\": "));

        // A hand-written annotation's id is no alias: its host resolves it, not the decode.
        let hand = format!("start = {}\nend = {}", at(1), at(2));
        let (rec, p) = table(
            &body(at(1) + 2).replace(&format!("ref = \"wire/transfer/{}\"", at(1) + 2), &hand),
        );
        let mut r = bound(&rec, &DecodeOptions::default());
        let mut feed = Feed::new(&p, None, vec![]);
        assert_eq!(feed.feed(&mut r), None);
        assert_eq!(feed.refused(), Some("span names no annotation \"read\""));
    }

    /// A settings change decodes the walked chain again: the next feed says the walk failed and
    /// that nothing more comes, so the fold completes with what it had.
    #[test]
    fn a_feed_whose_walk_is_let_go_says_so_and_ends() {
        let body = "[[persistence]]\nid = \"t\"\nanchor = \"wire/transfer\"\naround = \"-100ns..100ns\"\n\
                    traces = [{ channel = \"SWCLK\" }]\n";
        let (rec, p) = table(body);
        let mut r = bound(&rec, &DecodeOptions::default());
        let mut feed = Feed::new(&p, Some(0..rec.length()), vec![]);
        assert_eq!(feed.feed(&mut r), None, "the first feed starts the walk");
        r.host.step().unwrap();
        r.after_step();
        let turnaround = vec![("turnaround".to_owned(), Setting::Int(2))];
        r.rebind(0, &turnaround).unwrap();
        let given = feed.feed(&mut r).expect("the end");
        assert!(given.done);
        assert_eq!(feed.failed(), Some("a chain it walked was decoded again"));
        assert_eq!(feed.feed(&mut r), None, "an ended feed gives nothing more");
    }
}
