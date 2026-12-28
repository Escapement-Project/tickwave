//! What a card shows of an item beside what `selected` says of it: its cells, its place in its row,
//! what it is part of, whether it is an error a reader may expect, and what else happened while it
//! lasted. It comes in the one answer with the item, so that a step from item to item asks once. Of
//! a note, which the page knows, only what happened while it lasted.

use super::lane::Over;
use super::{BIT, Columns, GroupKey, Key, Session, joined};
use escapement_tickwave_decode::recipe::Input;
use escapement_tickwave_decode::{Id, Item, KindId, Schema};
use escapement_tickwave_present::cells::{Cell, cells, read_as};
use escapement_tickwave_present::decoding::clock_port;
use escapement_tickwave_present::moment::{self, Line, moment, wire_did};
use escapement_tickwave_present::selected::{Panelled, part_elements};
use escapement_tickwave_present::{Kept, driver_paint, field_name, heading};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_brief;
use escapement_tickwave_view::{ChannelKind, Error};
use serde_json::{Value as Json, json};
use std::ops::Range;
use std::sync::atomic::AtomicBool;

/// How wide, in points, what else happened is drawn: near what a card has for it, so that what
/// would crowd there comes as counts.
const WIDE: u16 = 800;

/// The stretch of the axis a card asks what else happened over, as `window` holds that: an item's
/// of analysis `a`, or a note's, which is of none.
struct Meanwhile<'a> {
    analyses: &'a [Panelled<'a>],
    a: Option<usize>,
    span: Range<i64>,
    window: &'a Range<i64>,
}

/// A wire a card says what it did: its channel, whether a decoder reads it as its clock, and the
/// analysis that paints it.
struct Wire<'a> {
    channel: &'a str,
    clock: bool,
    by: Option<usize>,
}

/// The item a card is of: `id`, item `item` of analysis `a`, as `window` holds it.
pub(super) struct Of<'a> {
    pub analyses: &'a [Panelled<'a>],
    pub a: usize,
    pub id: Id,
    pub item: &'a Item,
    pub window: Range<i64>,
}

/// Has `lane`, what an analysis of `schema` draws, draw the `lines` of text its items spell in their
/// place, one that something went wrong in marked as the item was.
fn in_lines(lane: &mut Json, schema: &Schema, lines: &[Line]) {
    let (_, rows) = schema.layout();
    let row = |id: Id| rows.get(usize::from(id.kind.0)).map_or(0, |r| r.start);
    let items = lane["items"].take();
    let wrong: Vec<f64> = (items.as_array().into_iter().flatten())
        .filter(|i| i["wrong"].is_object())
        .filter_map(|i| i["start"].as_f64())
        .collect();
    let line = |l: &Line| {
        let (start, end) = (l.at.start as f64, l.at.end as f64);
        let mut out = json!({
            "key": Key::from(l.first),
            "start": start,
            "end": end,
            "open": false,
            "cut": null,
            "lane": row(l.first),
            "row": row(l.first),
            "condition": false,
            "labels": [l.text],
            "hover": l.text,
            "parts": [],
        });
        if wrong.iter().any(|&at| start <= at && at < end) {
            out["wrong"] = json!({"both": null, "error": [], "apart": false});
        }
        out
    };
    lane["items"] = lines.iter().map(line).collect();
    if let Some(lane) = lane.as_object_mut() {
        lane.remove("density");
    }
}

impl Session {
    /// `answer`, `select`'s of the same item, with the rest of what its card shows.
    pub(super) fn with_card(&self, answer: Json, of: &Of<'_>) -> Json {
        let r = &self.running;
        let &Of { a, item, .. } = of;
        let an = &of.analyses[a];
        let cells = cells(an.schema, an.labels, an.items, item);
        let at = |id: Id| self.at(a, id, &of.window);
        // The next one after those shown, where the list opens at the rest.
        let after = (cells.more > 0).then(|| {
            let parts = an.items.values().filter(|i| i.parent == Some(of.id));
            let shown = |i: &&Item| cells.cells.iter().any(|c| c.part == Some(i.id));
            let left = parts.filter(|i| !shown(i)).min_by_key(|i| (i.start, i.id));
            left.map(|i| at(i.id))
        });
        let parent = (item.parent).and_then(|id| an.items.get(&id)).map(
            |up| json!({"at": at(up.id), "says": heading(an.schema, an.labels, an.items, up)}),
        );
        let error = self.error_of(of);
        // Also where a reader expects it: saying so moves nothing on the card.
        let wrong = !error.is_null();
        let nth = r.nth(a, &of.window, &of.id).map(|(n, all)| json!([n, all]));
        let drawn: Vec<Json> = (cells.cells.iter()).map(|c| self.cell(of, c)).collect();
        joined(
            answer,
            [
                ("cells", Json::Array(drawn)),
                ("moreCells", json!(cells.more)),
                ("after", json!(after.flatten())),
                ("parent", json!(parent)),
                ("nth", json!(nth)),
                ("inRow", self.beside_in_row(of)),
                ("error", error),
                ("moment", self.item_moment(of, wrong)),
            ],
        )
    }

    /// The items just before and after it among all that its row holds, of whatever kind: what
    /// `nth` counts, where `select`'s own are of its kind. Null where its analysis's index hasn't
    /// read as far, and for an item from the summaries alone, as there.
    fn beside_in_row(&self, of: &Of<'_>) -> Json {
        let &Of { a, id, .. } = of;
        let an = &of.analyses[a];
        let row = |k: usize| an.schema.kinds.get(k).map(|kind| kind.row);
        let own = row(usize::from(id.kind.0));
        let others: Vec<KindId> = (0..an.schema.kinds.len())
            .filter(|&k| row(k) != own)
            .map(|k| KindId(k as u16))
            .collect();
        let listed = (self.indexes.get(a)).filter(|_| an.items.contains_key(&id));
        let shown = listed.map(|index| index.shown(&others, false));
        let place = shown.as_ref().and_then(|s| s.row(id));
        let at = |n: Option<usize>| {
            let id = *shown.as_ref()?.rows(n?..n? + 1).first()?;
            Some(self.at(a, id, &of.window))
        };
        json!({
            "previous": at(place.and_then(|n| n.checked_sub(1))),
            "next": at(place.map(|n| n + 1)),
        })
    }

    /// What happened over `span`, a note's: what each wire among the `channels` it names did, and
    /// what each decoder found, with the ranges to `fetch` for it to say more of the wires, as a
    /// plan's. Null where the note is too long for it (`moment::of_note`).
    pub fn note_moment(&self, span: Range<i64>, channels: &[String]) -> Json {
        if !moment::of_note(&span, self.running.recording.timebase()) {
            return Json::Null;
        }
        let window = self.window_asked();
        let meanwhile = Meanwhile {
            analyses: &self.panelled(&window),
            a: None,
            span,
            window: &window,
        };
        let (rec, painted) = (&self.running.recording, self.running.painted());
        let wire = |c: &&String| {
            let kind = rec.channel(c).map(|c| &rec.channels()[c].kind);
            matches!(kind, Some(ChannelKind::Digital))
        };
        let mut wires: Vec<Wire<'_>> = (channels.iter().filter(wire))
            .map(|c| Wire {
                channel: c,
                clock: (0..self.running.lanes.len())
                    .any(|k| self.inputs(k).any(|(on, clock)| on == c && clock)),
                by: painted.iter().find(|(p, _)| p == c).map(|&(_, k)| k),
            })
            .collect();
        wires.sort_by_key(|w| w.by.is_none());
        let missed = |w: &Wire<'_>| self.wire_moves(w.channel, &meanwhile.span).err();
        let fetch = self.joined(wires.iter().filter_map(missed).flatten().collect());
        joined(
            self.moment(&meanwhile, false, &wires),
            [("fetch", json!(fetch))],
        )
    }

    /// Item `id` of analysis `k` as a page finds it: where it lies, as far as that is known.
    pub(super) fn at(&self, k: usize, id: Id, window: &Range<i64>) -> Json {
        let (start, end, frame_end) = self.position(k, id, window);
        json!({"analysis": k, "key": Key::from(id), "start": start, "end": end, "frameEnd": frame_end})
    }

    /// A cell, with the elements of the sequence its field has.
    fn cell(&self, of: &Of<'_>, c: &Cell) -> Json {
        let (a, r) = (of.a, &self.running);
        let an = &of.analyses[a];
        let axis = |t| an.map.axis_saturating(t) as f64;
        let part = c.part.and_then(|id| an.items.get(&id));
        let error = part.is_some_and(|i| r.is_error(a, an.items, i));
        let read = read_as(an.schema, an.items, of.item).unwrap_or(of.item);
        let field = (read.fields.iter())
            .filter(|_| c.part.is_none())
            .find(|f| f.span == Some(c.span) && field_name(an.schema, read, f) == c.name);
        let tb = r.recording.timebase();
        let (elements, more) = field.map_or((vec![], 0), |f| {
            part_elements(an.schema, &an.map, tb, read, f)
        });
        let elements: Vec<Json> = (elements.into_iter())
            .map(|(name, value, at)| json!([name, value, at]))
            .collect();
        json!({
            "name": c.name,
            "texts": c.texts,
            "start": axis(c.span.start),
            "end": axis(c.span.end),
            "driver": c.driver.map(|d| &an.schema.roles[usize::from(d.0)]),
            "part": c.part.map(|id| self.at(a, id, &of.window)),
            "line": c.line,
            "error": error,
            "elements": elements,
            "moreElements": more,
        })
    }

    /// What a reader who expects the item's error expects (`Running::expects_with`): the item's own,
    /// or the first that happened to it. Null where nothing went wrong with it.
    fn error_of(&self, of: &Of<'_>) -> Json {
        let (a, r) = (of.a, &self.running);
        let an = &of.analyses[a];
        let is = |i: &Item| {
            let (common, expected) = r.expects_with(a, an.items, i)?;
            Some((i.id, common, expected))
        };
        let own = is(of.item);
        let theirs = || {
            let end = of.item.end.unwrap_or(i64::MAX);
            let within = an.items.values().take_while(|i| i.id.anchor <= end);
            let mut errors: Vec<_> = (within.filter(|i| i.parent == Some(of.id)))
                .filter_map(is)
                .collect();
            // One that is expected doesn't hide another that isn't.
            errors.sort_by_key(|&(_, _, expected)| expected);
            errors.into_iter().next()
        };
        let Some((id, common, expected)) = own.or_else(theirs) else {
            return Json::Null;
        };
        let key = GroupKey::from(&common);
        json!({"of": key, "says": self.group_says(&key), "expected": expected, "own": id == of.id})
    }

    /// What the errors of a group are called: their words, or the name of their kind.
    pub(super) fn group_says(&self, of: &GroupKey) -> String {
        match of {
            GroupKey::Words(says) => says.clone(),
            &GroupKey::Kind { analysis, kind } => (self.running.lanes.get(analysis))
                .and_then(|l| l.schema.kinds.get(usize::from(kind)))
                .map_or(String::new(), |k| k.name.to_string()),
            GroupKey::Notes => "notes".to_owned(),
        }
    }

    /// What happened while the item lasted, further around one that went `wrong`.
    fn item_moment(&self, of: &Of<'_>, wrong: bool) -> Json {
        let (start, _, end) = self.position(of.a, of.id, &of.window);
        let (Some(start), Some(end)) = (start, end) else {
            return Json::Null;
        };
        let meanwhile = Meanwhile {
            analyses: of.analyses,
            a: Some(of.a),
            span: start as i64..end as i64,
            window: &of.window,
        };
        self.moment(&meanwhile, wrong, &self.wires_of(of.a))
    }

    /// The stretch of the axis to draw, and how long that is, what the window's decode `lacks` of
    /// what may be said (`Window::around`), what each of `wires` did, and what each other decoder
    /// found (`moment::moment`).
    fn moment(&self, of: &Meanwhile<'_>, wrong: bool, wires: &[Wire<'_>]) -> Json {
        let (r, span) = (&self.running, &of.span);
        let (length, tb) = (r.recording.length(), r.recording.timebase());
        let is_error = |k: usize, i: &Item| r.is_error(k, of.analyses[k].items, i);
        let m = moment(of.analyses, of.a, span, wrong, &(0..length), tb, is_error);
        let reach = moment::reach(span, &(0..length));
        let lacks = (r.derived_beside(of.a, &reach, of.window) != reach)
            .then_some([reach.start, reach.end]);
        let long = m.stretch.end - m.stretch.start;
        let step = of.a.map_or(Ratio::ONE, |a| of.analyses[a].map.m());
        let over = Over {
            window: &m.stretch,
            width: f32::from(WIDE),
            columns: &Columns {
                x0: m.stretch.start as f64,
                per: long as f64 / f64::from(WIDE),
                count: usize::from(WIDE),
            },
            bit: BIT,
            lead: true,
        };
        let mut wrongs = self.wrongs.borrow_mut();
        let beside: Vec<Json> = (m.beside.iter())
            .map(|b| {
                let k = b.analysis;
                let wrong = wrongs.of(r, k, r.source(k, &m.stretch).store);
                let mut lane = over.lane(r, k, wrong, &mut Kept::default());
                if !b.lines.is_empty() {
                    in_lines(&mut lane, &r.lanes[k].schema, &b.lines);
                }
                json!({
                    "lane": lane,
                    "analysis": b.analysis,
                    "at": b.item.map(|id| self.at(b.analysis, id, of.window)),
                    "error": b.wrong,
                    "texts": b.texts,
                    "when": b.when,
                })
            })
            .collect();
        json!({
            "wide": WIDE,
            "stretch": [m.stretch.start as f64, m.stretch.end as f64],
            "says": format_brief(long, tb, step),
            "lacks": lacks,
            "wires": wires.iter().map(|w| self.wire(w, of, &m.stretch)).collect::<Json>(),
            "beside": beside,
        })
    }

    /// The channels analysis `k` reads itself, each with whether that is its clock.
    fn inputs(&self, k: usize) -> impl Iterator<Item = (&str, bool)> {
        let r = &self.running;
        let id = r.lanes[k].id;
        let clock = clock_port(r.host.definition(id));
        let table = (self.recipe.analyses.iter()).find(|t| t.id == r.host.name(id));
        let inputs = table.into_iter().flat_map(|t| &t.inputs);
        inputs.filter_map(move |(port, on)| match on {
            Input::Channel(c) => Some((c.as_str(), Some(port.as_str()) == clock)),
            Input::Analysis(_) => None,
        })
    }

    /// The wires that the decoder of analysis `a`'s items reads, the one it paints first.
    fn wires_of(&self, a: usize) -> Vec<Wire<'_>> {
        let r = &self.running;
        let chain = |k: usize| {
            let under = std::iter::successors(Some(a), |&k| r.lanes[k].reads);
            under.into_iter().any(|j| j == k)
        };
        let painted = r.painted().into_iter().find(|&(_, k)| chain(k));
        let mut wires: Vec<Wire<'_>> = (self.inputs(r.lanes[a].root))
            .map(|(channel, clock)| Wire {
                channel,
                clock,
                by: (painted.as_ref().filter(|(p, _)| p == channel)).map(|&(_, k)| k),
            })
            .collect();
        wires.sort_by_key(|w| w.by.is_none());
        wires
    }

    /// What a wire did, null where the bytes to say it aren't here yet, and who drove it over
    /// `stretch`.
    fn wire(&self, w: &Wire<'_>, of: &Meanwhile<'_>, stretch: &Range<i64>) -> Json {
        let drivers =
            w.by.and_then(|k| self.running.drivers(k, of.window, &of.span));
        let drivers = drivers.as_ref().map(|(_, names)| &names[..]);
        let moves = self.wire_moves(w.channel, &of.span).ok();
        json!({
            "channel": w.channel,
            "did": moves.map(|(level, n)| wire_did(level, n, w.clock, drivers)),
            "paint": w.by.map(|k| self.paint(k, of.window, stretch)),
        })
    }

    /// Who drove the wire that analysis `k` paints over `stretch`, and which analysis says so: flat,
    /// a role's place, and from where to where, as a track's paint is written.
    fn paint(&self, k: usize, window: &Range<i64>, stretch: &Range<i64>) -> Json {
        let (lane, src) = (&self.running.lanes[k], self.running.source(k, window));
        let every = f32::INFINITY;
        let paint = driver_paint(
            &lane.schema,
            src.items,
            src.density,
            &lane.map,
            stretch,
            every,
        );
        let spans: Vec<f64> = (paint.into_iter())
            .flat_map(|d| [f64::from(d.role), d.span.start as f64, d.span.end as f64])
            .collect();
        json!({"by": k, "spans": spans})
    }

    /// The level of channel `name` as `span` begins, and how many edges it has until its end. Else
    /// the ranges it takes that the session doesn't hold: it fetches none for it.
    fn wire_moves(&self, name: &str, span: &Range<i64>) -> Result<(bool, u64), Vec<(u64, u32)>> {
        let rec = &self.running.recording;
        let go_on = AtomicBool::new(false);
        let read = |c: usize| -> Result<(bool, u64), Error> {
            let (level, _) = rec.edges(c, span.start, span.start + 1, &go_on)?;
            Ok((level, rec.edge_count(c, span.start, span.end, &go_on)?))
        };
        self.held.planning();
        let moves = rec.channel(name).map(read);
        let missed = self.held.planned();
        moves.and_then(Result::ok).ok_or(missed)
    }
}
