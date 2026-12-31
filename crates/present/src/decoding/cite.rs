//! A sidecar's aliases of decoded items, each resolved into a marker as `annotations check
//! --decode` resolves it (ANNOTATIONS.md, "Decoded items"): a summary from the decode record, any
//! other item derived from the record's latest checkpoint before its anchor, or found in the chain
//! drawn for the view's window where that chain derived from one, and where the record doesn't give
//! its chain, from the forward pass once that has passed it.
//!
//! A marker is current where its item comes from the record, or from a pass under the view's
//! settings that has passed it; pending where no such result has reached its anchor yet; and
//! missing where one has, with no item at the citation.

use std::ops::Range;

use super::reads::NotYet;
use super::{Record, Running};
use escapement_tickwave_decode::{AnalysisId, Host, Id, Item, Span, StoppedAt, Tick, WindowId};
use escapement_tickwave_view::format::annotations::{Annotation, Citation, Pending};
use escapement_tickwave_words::tr;

/// A sidecar's alias of a decoded item, as the decode resolves it.
pub struct Cite {
    /// Its place in sidecar order.
    pub place: usize,
    pub alias: Pending,
    /// The lane of the analysis it cites and the item's id, or why the citation names none of
    /// the analyses bound.
    at: Result<(usize, Id), String>,
    pub state: Cited,
    /// The window chain deriving its item and the span it reads.
    deriving: Option<(WindowId, Span)>,
    /// The span to derive it over next, where its item ran on past the one before.
    longer: Option<Span>,
    /// A citation a page watches (`Running::watch`) rather than an alias of the sidecar: resolved
    /// as one, and drawn nowhere.
    watched: bool,
    late_read: LateRead,
    /// Whether it may have changed since `take_changed` last said.
    changed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LateRead {
    Off,
    Requested,
    Finished,
}

impl Cite {
    /// The window chain deriving its item, for a measurement.
    pub fn deriving_window(&self) -> Option<WindowId> {
        self.deriving.as_ref().map(|(w, _)| *w)
    }
}

/// A marker a decode resolves from a sidecar's alias of a decoded item (ANNOTATIONS.md, "Decoded
/// items"): where it draws, on the axis, its place in sidecar order, its label, how it looks, and
/// what the pointer resting on it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub tick: i64,
    pub arrival: u64,
    pub text: String,
    pub look: Look,
    pub hover: String,
}

/// A sidecar's alias of a decoded item as a view's annotation lane draws it: its place in sidecar
/// order, the lane of the analysis it cites (None where it names none bound), its anchor on the
/// axis, where its lane and label sit in every state, how it looks and why, and the annotation it
/// stands for: the alias resolved while current, else its own fields at its anchor. `deriving`
/// while a window chain derives its item from the record's checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Aliased {
    pub place: usize,
    pub analysis: Option<usize>,
    pub anchor: i64,
    pub look: Look,
    /// Where it stands, as the decoder dialog says it.
    pub state: String,
    pub deriving: bool,
    pub annotation: Annotation,
}

/// How a cited marker draws: current, as any marker; pending, pale and dashed, as a provisional
/// window's items; missing, dashed in the attention ink. Each keeps its label in its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Current,
    Pending,
    Missing,
}

/// Where a cited item stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Cited {
    /// Its item, resolved: from the record, or from a pass under the view's settings.
    Current {
        marker: Box<Annotation>,
        record: bool,
    },
    /// No final result has reached its anchor yet, and why.
    Pending(String),
    /// A final result holds no item at the citation, and why.
    Missing(String),
}

/// Whether analysis `a`'s forward run will start no item before tick `t` of its timeline: it is
/// over, or its start frontier is at or past `t`. An item starts at or before its anchor.
fn started_past(host: &Host, a: AnalysisId, t: Tick) -> bool {
    host.over(a) || host.start_frontier(a) >= t
}

impl Running {
    /// The lane of the analysis `citation` cites and the item's id, or why it names none of the
    /// analyses bound.
    pub fn find(&self, citation: &str) -> Result<(usize, Id), String> {
        let cited = Citation::parse(citation)?;
        let a = (self.host.index(cited.analysis)).ok_or_else(|| {
            let analysis = format!("{:?}", cited.analysis);
            tr!("its analysis {analysis} isn't decoded", analysis)
        })?;
        let k = (self.lanes.iter().position(|l| l.id == a)).ok_or_else(|| {
            let analysis = format!("{:?}", cited.analysis);
            tr!("its analysis {analysis} isn't drawn", analysis)
        })?;
        let schema = &self.lanes[k].schema;
        let kind = (schema.kind_id(cited.kind)).ok_or_else(|| {
            let kind = format!("{:?}", cited.kind);
            tr!("{name} has no kind {kind}", name = cited.analysis, kind)
        })?;
        let disc = cited.disc()?;
        let mut id = Id::new(kind, cited.anchor);
        id.disc = disc;
        Ok((k, id))
    }

    /// Takes the recording's aliases of decoded items, each linked to its analysis's lane.
    pub(super) fn take_aliases(&mut self, aliases: Vec<(usize, Pending)>) {
        self.cites = (aliases.into_iter())
            .map(|(place, alias)| Cite {
                place,
                alias,
                at: Err(String::new()),
                state: Cited::Pending(tr!("not resolved yet").into()),
                deriving: None,
                longer: None,
                watched: false,
                late_read: LateRead::Off,
                changed: true,
            })
            .collect();
        self.link_cites();
    }

    /// Resolves the decoded item `citation` names as an alias with no fields of its own resolves,
    /// for a page that cites it directly, as a reference to it asks: its state comes from
    /// `alias_state` under the citation, and it joins no lane, marker or line. Whether it was new.
    pub fn watch(&mut self, citation: &str) -> bool {
        if self.cites.iter().any(|c| c.alias.id == citation) {
            return false;
        }
        let alias = Pending {
            id: citation.to_owned(),
            citation: citation.to_owned(),
            label: None,
            kind: None,
            text: None,
            paint: None,
            values: None,
        };
        self.cites.push(Cite {
            place: self.cites.len(),
            alias,
            at: Err(String::new()),
            state: Cited::Pending(tr!("not resolved yet").into()),
            deriving: None,
            longer: None,
            watched: true,
            late_read: LateRead::Off,
            changed: false,
        });
        self.link_cites();
        true
    }

    /// Ask the worker to resolve an item by citation. Returns true for a new request.
    pub fn request_citation(&mut self, citation: &str) -> Result<bool, String> {
        if self.cites.iter().any(|c| c.alias.citation == citation) {
            return Ok(false);
        }
        self.request_item(citation)
    }

    /// As `request_citation`, for a page or an app that shows the item by its own words: asked for
    /// beside any alias of the sidecar's that cites it.
    pub fn request_item(&mut self, citation: &str) -> Result<bool, String> {
        self.find(citation)?;
        let new = self.watch(citation);
        if new && let Some(cite) = self.cites.last_mut() {
            cite.late_read = LateRead::Requested;
        }
        Ok(new)
    }

    /// The span, lane and item for a citation the view watches or a sidecar names.
    pub fn citation_target(
        &self,
        citation: &str,
    ) -> Result<Option<(Range<i64>, usize, Id)>, String> {
        let Some(cite) = self.cites.iter().find(|c| c.alias.citation == citation) else {
            return Ok(None);
        };
        match &cite.state {
            Cited::Current { marker, .. } => {
                let (lane, item) = cite.at.clone()?;
                Ok(Some((
                    marker.start..marker.end.unwrap_or(marker.start),
                    lane,
                    item,
                )))
            }
            Cited::Pending(_) => Ok(None),
            Cited::Missing(why) => Err(why.clone()),
        }
    }

    /// Links each alias to the lane of the analysis it cites, and has each such analysis's forward
    /// runs keep whole every item at an anchor cited, which a pass that keeps none otherwise
    /// drops.
    pub(super) fn link_cites(&mut self) {
        let at: Vec<_> = (self.cites.iter())
            .map(|c| self.find(&c.alias.citation))
            .collect();
        for (c, at) in self.cites.iter_mut().zip(at) {
            if c.at != at {
                c.at = at;
                c.changed = true;
            }
        }
        for k in 0..self.lanes.len() {
            let keep: Vec<Span> = (self.cites.iter())
                .filter_map(|c| c.at.as_ref().ok().filter(|(l, _)| *l == k))
                .map(|(_, id)| Span {
                    start: id.anchor,
                    end: id.anchor.saturating_add(1),
                })
                .collect();
            if !keep.is_empty() {
                self.host.set_keep(self.lanes[k].id, keep);
            }
        }
    }

    /// Starts again each alias of an analysis of the chains of wire analysis lanes `fresh`, which
    /// a change decodes again or has the record give again.
    pub(super) fn reset_cites(&mut self, fresh: &[usize]) {
        for c in &mut self.cites {
            let Ok((k, _)) = c.at else { continue };
            if !fresh.contains(&self.lanes[k].root) {
                continue;
            }
            if let Some((w, _)) = c.deriving.take() {
                self.host.retire(w);
            }
            c.longer = None;
            c.state = Cited::Pending(tr!("not resolved yet").into());
            if c.late_read == LateRead::Finished {
                c.late_read = LateRead::Requested;
            }
            c.changed = true;
        }
    }

    /// Ends each derive an alias has under way from the record's checkpoints of wire analysis lane
    /// `root`'s chain, which broke: nothing would look at it again, and the pass gives the alias.
    pub(super) fn end_cited_derives(&mut self, root: usize) {
        for c in &mut self.cites {
            if (c.at.as_ref()).is_ok_and(|&(k, _)| self.lanes[k].root == root)
                && let Some((w, _)) = c.deriving.take()
            {
                self.host.retire(w);
                (c.longer, c.changed) = (None, true);
            }
        }
    }

    /// Resolves each alias as far as the record and the forward pass let it. Whether a marker's
    /// state changed.
    pub(super) fn cite(&mut self) -> bool {
        let mut changed = false;
        for c in 0..self.cites.len() {
            let deriving = self.cites[c].deriving.is_some();
            let state = self.resolve(c);
            if state != self.cites[c].state {
                self.cites[c].state = state;
                changed = true;
                self.cites[c].changed = true;
            } else if deriving != self.cites[c].deriving.is_some() {
                // A derive started or ended: the annotation says so, the marker doesn't.
                self.cites[c].changed = true;
            }
        }
        changed
    }

    /// The bytes the derives `cite` would start now read, for a host that fetches them ahead of
    /// its first step, as `plan` gives a window's: each alias's that `derive_due` gives. Err where
    /// an index page isn't held, with every other range still planned.
    pub fn plan_cites(&self) -> Result<Vec<(u64, u32)>, String> {
        let (mut out, mut failed) = (vec![], None);
        for c in &self.cites {
            if let Some((root, span)) = self.derive_due(c) {
                self.plan_derive(root, span, true, &mut out, &mut failed);
            }
        }
        super::planned(out, failed)
    }

    /// The derive `resolve` starts for alias `c` now: the wire analysis lane of its chain, and the
    /// span it derives from the record's latest checkpoint before the alias's anchor, or from the
    /// chain's start where the chain is held there. None where `resolve` takes the alias without
    /// one, or its derive is under way.
    fn derive_due(&self, c: &Cite) -> Option<(usize, Span)> {
        let (k, id) = *c.at.as_ref().ok()?;
        let lane = &self.lanes[k];
        let settled = matches!(
            c.state,
            Cited::Current { record: true, .. } | Cited::Missing(_)
        );
        let summary = lane.schema.kind(id.kind).is_some_and(|d| d.summary);
        if settled || (summary && lane.summaries.is_some()) || c.deriving.is_some() {
            return None;
        }
        let reading = self.checkpoints(lane.root)?;
        // Before the record's first checkpoint, only a chain held at its start derives.
        let root = self.lanes[lane.root].id;
        if reading.latest_at(root, id.anchor).is_none() && !self.host.held(root) {
            return None;
        }
        Some((lane.root, self.cited_span(c, k, id)))
    }

    /// The span to derive alias `c`'s item `id` of lane `k` over next.
    fn cited_span(&self, c: &Cite, k: usize, id: Id) -> Span {
        c.longer.unwrap_or_else(|| Span {
            start: id.anchor,
            end: id
                .anchor
                .saturating_add(self.host.reads_past(self.lanes[k].id)),
        })
    }

    /// Where alias `c` stands now, a derive started or carried on where it needs one.
    fn resolve(&mut self, c: usize) -> Cited {
        let (k, id) = match &self.cites[c].at {
            Ok(at) => *at,
            Err(why) => return Cited::Missing(why.clone()),
        };
        // From the record, resolved once until a change starts it again.
        if self.cites[c].late_read == LateRead::Finished
            || matches!(self.cites[c].state, Cited::Current { record: true, .. })
            || (matches!(self.cites[c].state, Cited::Missing(_)) && self.checkpoints_of(k))
        {
            return self.cites[c].state.clone();
        }
        let lane = &self.lanes[k];
        let summary = lane.schema.kind(id.kind).is_some_and(|d| d.summary);
        if summary && let Some(store) = &lane.summaries {
            return match store.items().get(&id) {
                Some(item) => self.current(c, k, item, &[], true),
                None => Cited::Missing(tr!("the decode record holds no such summary").into()),
            };
        }
        // None before the record's first checkpoint, with the chain's pass under way.
        if self.checkpoints_of(k)
            && let Some(state) = (self.windowed(c, k, id)).or_else(|| self.derived(c, k, id, true))
        {
            return state;
        }
        let state = self.passed(c, k, id);
        if self.cites[c].late_read == LateRead::Requested
            && matches!(state, Cited::Missing(_))
            && !self.checkpoints_of(k)
        {
            let recovered = self.derived(c, k, id, false).unwrap_or(state);
            if !matches!(recovered, Cited::Pending(_)) {
                self.cites[c].late_read = LateRead::Finished;
            }
            return recovered;
        }
        state
    }

    /// Whether lane `k`'s chain takes the record's checkpoints.
    fn checkpoints_of(&self, k: usize) -> bool {
        self.checkpoints(self.lanes[k].root).is_some()
    }

    /// Alias `c`'s item `id` of lane `k`, of a chain that takes the record's checkpoints, from the
    /// chain drawn for the window last asked for, where that chain derived from a checkpoint
    /// rather than ahead of the pass and holds the item closed: current from the record, as its
    /// own derive would give it, so an element that found the item there has its label with it.
    /// That derive, where under way, stops. None where no such chain holds it, or the item there
    /// doesn't resolve the alias. Without the record, a label that reads a summary, as a stretch
    /// reads its group, can still grow once the pass closes the summary: there the pass resolves
    /// the alias.
    fn windowed(&mut self, c: usize, k: usize, id: Id) -> Option<Cited> {
        let lane = &self.lanes[k];
        let chain = (self.chains[lane.root].drawn.as_ref()).filter(|w| !w.provisional)?;
        let items = self.host.window_run(chain.id, lane.id)?.store().items();
        let item = items.get(&id).filter(|i| i.end.is_some())?;
        let state = self.current(c, k, item, &[items], true);
        if !matches!(state, Cited::Current { .. }) {
            return None;
        }
        if let Some((w, _)) = self.cites[c].deriving.take() {
            self.host.retire(w);
        }
        Some(state)
    }

    /// Alias `c`'s item `id` of lane `k`, derived in a window chain from the record's latest
    /// checkpoint before its anchor: pending until the chain settles, then current, or missing
    /// where the chain holds no such item. An item still open across the window's end is derived
    /// again over a window twice as long. None where the anchor lies before the record's first
    /// checkpoint and the chain isn't held at its start, so only its pass gives the item.
    fn derived(&mut self, c: usize, k: usize, id: Id, record: bool) -> Option<Cited> {
        let a = self.lanes[k].id;
        let pending = || {
            Cited::Pending(
                if record {
                    tr!("deriving it from the decode record's checkpoint")
                } else {
                    tr!("reading its span again under these settings")
                }
                .into(),
            )
        };
        let Some((w, span)) = self.cites[c].deriving else {
            let cite = &self.cites[c];
            let span = match record {
                true => self.derive_due(cite)?.1,
                false => self.cited_span(cite, k, id),
            };
            let derived = match self.derive_item(k, span, record) {
                Ok(w) => w,
                Err(NotYet::Unread) => return Some(pending()),
                // A checkpoint that broke leaves the chain to its pass.
                Err(NotYet::Failed(_)) => None,
            };
            self.cites[c].longer = None;
            self.cites[c].deriving = Some((derived?, span));
            return Some(pending());
        };
        if self.host.window_run(w, a).is_none() {
            // Retired, as a change decoding the chain again retires it.
            self.cites[c].deriving = None;
            return Some(pending());
        }
        if !self.host.window_settled(w) {
            return Some(pending());
        }
        if record && let Record::Read { reading, .. } = &self.record {
            reading.close_summaries(&mut self.host, w);
        }
        let run = self.host.window_run(w, a)?;
        let items = run.store().items();
        let state = match items.get(&id) {
            Some(item) if item.end.is_some() => Some(self.current(c, k, item, &[items], record)),
            item if let Some(why) = self.stopped_short(k, id, item, run.stopped()) => {
                Some(Cited::Missing(why))
            }
            Some(_) => None,
            None => Some(Cited::Missing(
                if record {
                    tr!("decoding from the decode record finds no item there")
                } else {
                    tr!("the decoder finds no item there")
                }
                .into(),
            )),
        };
        self.host.retire(w);
        self.cites[c].deriving = None;
        if state.is_some() {
            return state;
        }
        // Open across the window's end: twice as long a window from the same checkpoint.
        self.cites[c].longer = Some(Span {
            start: span.start,
            end: (span.end).saturating_add(span.end.saturating_sub(span.start)),
        });
        self.derived(c, k, id, record)
    }

    fn derive_item(
        &mut self,
        k: usize,
        span: Span,
        record: bool,
    ) -> Result<Option<WindowId>, NotYet> {
        if record {
            let derived = self.derive_kept(self.lanes[k].root, span)?;
            return Ok(derived.map(|d| d.window));
        }
        let root = self.lanes[self.lanes[k].root].id;
        let derived = self
            .host
            .derive(root, span)
            .map_err(|why| why.to_string())?;
        if derived.provisional {
            self.host.retire(derived.window);
            return Ok(None);
        }
        Ok(Some(derived.window))
    }

    /// Alias `c`'s item `id` of lane `k` from the forward pass under the view's settings, which
    /// holds each item open and keeps whole each closed one at a cited anchor: current once the
    /// item has closed, missing once the pass starts nothing before the anchor and holds no such
    /// item, and pending until then.
    fn passed(&mut self, c: usize, k: usize, id: Id) -> Cited {
        let a = self.lanes[k].id;
        let kept = self.host.store(a).items();
        match kept.get(&id) {
            Some(item) if item.end.is_some() => return self.current(c, k, item, &[kept], false),
            item if let Some(why) = self.stopped_short(k, id, item, self.host.stopped(a)) => {
                return Cited::Missing(why);
            }
            Some(_) => {
                return Cited::Pending(
                    tr!("the pass with these settings holds its item open; it hasn't closed yet")
                        .into(),
                );
            }
            None => {}
        }
        if started_past(&self.host, a, id.anchor.saturating_add(1)) {
            return Cited::Missing(
                tr!("the decoder finds no item there with these settings").into(),
            );
        }
        Cited::Pending(tr!(
            "the pass with these settings hasn't reached it; decode record {state}",
            state = self.record_state(k)
        ))
    }

    /// Why lane `k` has no item `id` closed, where that is because its decoder stopped at `stop`:
    /// with `item` still open, or before it came to the item's anchor.
    fn stopped_short(
        &self,
        k: usize,
        id: Id,
        item: Option<&Item>,
        stop: Option<&StoppedAt>,
    ) -> Option<String> {
        let stop = stop.filter(|s| item.is_some() || s.at <= id.anchor)?;
        let (name, when) = (&self.lanes[k].name, self.stopped_when(k, stop));
        Some(match item {
            Some(_) => tr!("{name} stopped before it closed, at {when}", name, when),
            None => tr!("{name} stopped before it, at {when}", name, when),
        })
    }

    /// Alias `c` resolved with `item`, of lane `k`, a linked item its label reads found among
    /// `stores` and the lane's summaries: current, or missing where the item doesn't hold its
    /// anchor (`Item::holds_anchor`, as `annotations check` has it) or the alias names a value
    /// the item has.
    fn current(
        &self,
        c: usize,
        k: usize,
        item: &Item,
        stores: &[&std::collections::BTreeMap<Id, Item>],
        record: bool,
    ) -> Cited {
        if !item.holds_anchor() {
            return Cited::Missing(item.off_anchor());
        }
        let lane = &self.lanes[k];
        let summaries = lane.summaries.as_ref().map(|s| s.items());
        let closed = |id: &Id| {
            (stores.iter().find_map(|s| s.get(id)))
                .or_else(|| summaries.and_then(|s| s.get(id)))
                .filter(|i| i.end.is_some())
        };
        let name = self.host.name(lane.id);
        let schema = &self.host.definition(lane.id).schema;
        let decoded =
            (self.recipe).alias_item(&self.registry, name, schema, &lane.map, item, &closed);
        match self.cites[c].alias.resolve(decoded) {
            Ok(marker) => Cited::Current {
                marker: Box::new(marker),
                record,
            },
            Err(problems) => Cited::Missing(problems.join("; ")),
        }
    }

    /// Each alias as a marker a view draws: where its item starts, or its anchor until it is
    /// current, and its label in either case, so it keeps its row.
    pub fn cited_markers(&self) -> Vec<Marker> {
        (self.cites.iter())
            .filter(|c| !c.watched)
            .map(|c| self.marker_of(c))
            .collect()
    }

    /// Alias `c` as `cited_markers` gives it.
    fn marker_of(&self, c: &Cite) -> Marker {
        let anchor = self.anchor_of(c);
        let own = (c.alias.label.as_deref())
            .filter(|l| !l.is_empty())
            .unwrap_or(&c.alias.citation);
        let (tick, text, look, hover) = match &c.state {
            Cited::Current { marker, record } => {
                let number = marker.values.as_ref().and_then(|v| v.get("number"));
                let text = [number.map(String::as_str), marker.label.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
                let citation = &c.alias.citation;
                let hover = match record {
                    true => tr!(
                        "{text}\n{citation}: current, from the decode record",
                        text,
                        citation
                    ),
                    false => tr!(
                        "{text}\n{citation}: current, from the pass with these settings",
                        text,
                        citation
                    ),
                };
                (marker.start, text, Look::Current, hover)
            }
            Cited::Pending(why) => (
                anchor,
                own.to_owned(),
                Look::Pending,
                tr!(
                    "{label}\n{citation}: pending, {why}",
                    label = own,
                    citation = c.alias.citation,
                    why
                ),
            ),
            Cited::Missing(why) => (
                anchor,
                own.to_owned(),
                Look::Missing,
                tr!(
                    "{label}\n{citation}: missing, {why}",
                    label = own,
                    citation = c.alias.citation,
                    why
                ),
            ),
        };
        Marker {
            tick,
            arrival: c.place as u64,
            text,
            look,
            hover,
        }
    }

    /// Each alias as a view's annotation lane draws it.
    pub fn aliased(&self) -> Vec<Aliased> {
        (self.cites.iter())
            .filter(|c| !c.watched)
            .map(|c| self.aliased_of(c))
            .collect()
    }

    /// Alias `c` as `aliased` gives it.
    fn aliased_of(&self, c: &Cite) -> Aliased {
        let anchor = self.anchor_of(c);
        let (look, annotation) = match &c.state {
            Cited::Current { marker, .. } => (Look::Current, (**marker).clone()),
            other => {
                let alias = &c.alias;
                let cited = Citation::parse(&alias.citation)
                    .ok()
                    .map(|x| x.kind.to_owned());
                let look = match other {
                    Cited::Missing(_) => Look::Missing,
                    _ => Look::Pending,
                };
                let own = Annotation {
                    id: alias.id.clone(),
                    source: None,
                    target: Some(alias.citation.clone()),
                    start: anchor,
                    end: None,
                    channels: vec![],
                    label: alias.label.clone().filter(|l| !l.is_empty()),
                    kind: alias.kind.clone().or(cited),
                    text: alias.text.clone(),
                    paint: alias.paint.clone(),
                    measure: None,
                    values: alias.values.clone(),
                };
                (look, own)
            }
        };
        Aliased {
            place: c.place,
            analysis: c.at.as_ref().ok().map(|&(k, _)| k),
            anchor,
            look,
            state: state_of(&c.state),
            deriving: c.deriving.is_some(),
            annotation,
        }
    }

    /// Alias `i` of the sidecar's, in sidecar order, as `cited_markers`, `cited_lines` and
    /// `aliased` give it; None past the last. The sidecar's aliases come first in `cites`, the
    /// citations `watch` was given after them, so `i` is its place in `cites` too.
    pub fn alias_at(&self, i: usize) -> Option<(Marker, (String, String), Aliased)> {
        let c = self.cites.get(i).filter(|c| !c.watched)?;
        Some((self.marker_of(c), line_of(c), self.aliased_of(c)))
    }

    /// The annotation and its resolution state at this index in the sidecar's aliases.
    pub fn aliased_at(&self, i: usize) -> Option<Aliased> {
        let c = self.cites.get(i).filter(|c| !c.watched)?;
        Some(self.aliased_of(c))
    }

    /// The sidecar's alias of id `name`, its label and text its own whatever the item says, else the
    /// item of citation `name` once `request_item` has asked for it: as it stands now, with the
    /// item's id where its analysis is bound, and on the channels its chain reads, resolved or not.
    /// None for neither.
    pub fn cited(&self, name: &str) -> Option<(Aliased, Option<Id>)> {
        let c = self.cites.iter().find(|c| c.alias.id == name)?;
        let mut cited = self.aliased_of(c);
        if !c.watched {
            let label = c.alias.label.clone().filter(|l| !l.is_empty());
            cited.annotation.label = label.or_else(|| Some(c.alias.id.clone()));
            cited.annotation.text.clone_from(&c.alias.text);
        }
        if let (Some(k), true) = (cited.analysis, cited.look != Look::Current) {
            let id = self.host.name(self.lanes[k].id);
            cited.annotation.channels = self.recipe.chain_channels(&self.registry, id);
        }
        Some((cited, c.at.as_ref().ok().map(|at| at.1)))
    }

    /// The aliases of the sidecar's that may have changed in `cited_markers`, `cited_lines` or
    /// `aliased` since the last call, by their place in sidecar order (`alias_at`): those whose
    /// state or derive changed, or whose link a change moved. The first call after a bind gives
    /// every one.
    pub fn take_changed(&mut self) -> Vec<usize> {
        let mut out = vec![];
        for (i, c) in self.cites.iter_mut().enumerate() {
            if std::mem::take(&mut c.changed) && !c.watched {
                out.push(i);
            }
        }
        out
    }

    /// The citations `watch` was given, for a decode bound afresh to watch again.
    pub fn watched(&self) -> Vec<String> {
        (self.cites.iter())
            .filter(|c| c.watched)
            .map(|c| c.alias.citation.clone())
            .collect()
    }

    /// The label alias `id`'s item gives it while current, its own before the item's; None for
    /// any other state, or no alias of that id.
    pub fn alias_label(&self, id: &str) -> Option<String> {
        match &self.cites.iter().find(|c| c.alias.id == id)?.state {
            Cited::Current { marker, .. } => marker.label.clone(),
            _ => None,
        }
    }

    /// Where alias `id` stands in this view, as a reference's line says it: current with its
    /// label, or pending or missing and why; and the lane of the analysis it cites. None for an id
    /// no alias has.
    pub fn alias_state(&self, id: &str) -> Option<(Look, String, Option<usize>)> {
        let c = self.cites.iter().find(|c| c.alias.id == id)?;
        let k = c.at.as_ref().ok().map(|&(k, _)| k);
        Some(match &c.state {
            Cited::Current { marker, .. } => {
                let label = marker.label.as_deref().unwrap_or(&c.alias.citation);
                (Look::Current, tr!("current: {label}", label), k)
            }
            Cited::Pending(why) => (Look::Pending, tr!("pending, {why}", why), k),
            Cited::Missing(why) => (Look::Missing, tr!("missing, {why}", why), k),
        })
    }

    /// Alias `c`'s anchor on the axis: its citation's, through its analysis's mapping where it
    /// names one bound.
    fn anchor_of(&self, c: &Cite) -> i64 {
        match c.at {
            Ok((k, id)) => self.lanes[k].map.axis_saturating(id.anchor),
            Err(_) => (Citation::parse(&c.alias.citation)).map_or(0, |cited| cited.anchor),
        }
    }

    /// Each alias's id and where it stands, as the decoder dialog says it.
    pub fn cited_lines(&self) -> Vec<(String, String)> {
        (self.cites.iter())
            .filter(|c| !c.watched)
            .map(line_of)
            .collect()
    }
}

/// Alias `c` as `cited_lines` gives it.
fn line_of(c: &Cite) -> (String, String) {
    (c.alias.citation.clone(), state_of(&c.state))
}

/// Where a cited item stands, as the decoder dialog says it.
fn state_of(state: &Cited) -> String {
    match state {
        Cited::Current { record: true, .. } => tr!("current, from the decode record").into(),
        Cited::Current { record: false, .. } => {
            tr!("current, from the pass with these settings").into()
        }
        Cited::Pending(why) => tr!("pending, {why}", why),
        Cited::Missing(why) => tr!("missing, {why}", why),
    }
}
