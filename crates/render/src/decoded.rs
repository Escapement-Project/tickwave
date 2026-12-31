//! What a decode's rows draw over the window, as a view's rows draw it (web/src/render/decoded.ts).
//! Where an analysis's items crowd the window, each row draws where they start, at the band's opacity
//! for their rate, its conditions marked along its top, and each bits row where the items start whose
//! parts it draws; else each item is a box with the fullest label that fits
//! (`present::first_fitting`), those that overlap sharing their row's height, and its parts and bits in
//! their bits row. A row that says its items' text (`present::rows_said`) has a box for each stretch of
//! it in place of theirs. The row that stands for its decoder says what went wrong in the others too.
//! What a row draws is what the web's decode worker answers it (crates/decode-wasm's
//! `Session::answer_of`), from the same calls on `present`, once the decode has run to the
//! recording's end: an image has nothing provisional and nothing left to decode.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_decode::recipe::{self, Recipe, Registry, Stop};
use escapement_tickwave_decode::{ElementType, Id, Item, Schema, SeqId, Tick};
use escapement_tickwave_present::decoding::cite::{Aliased, Cited};
use escapement_tickwave_present::decoding::{
    Asked, BindFailure, Common, DecodeOptions, Hit, Lane, Running, SearchFor, Source,
};
use escapement_tickwave_present::rows::wires;
use escapement_tickwave_present::wrong::wrong;
use escapement_tickwave_present::{
    Kept, Lanes, SAID_APART, SAID_WIDEST, candidates, condition, every_cell, first_fitting,
    heading, part_texts, rows_said, said_in_row, summary_rows,
};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::format::annotations::roles::Role;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shade;

use crate::Error;
use crate::plot::{LABEL_PX, View, WASH};
use crate::scene::{Item as Drawn, Paint};
use crate::text::{Face, Text, elide};

/// The height of the row that stands for a decoder, of its other rows, and of each item where some
/// share a row's.
const DECODER: f64 = 32.0;
const OTHER: f64 = 24.0;
const SHARED: f64 = 20.0;
/// Room in a box around its label, and above and below it in its row.
const PAD: f64 = 3.0;
/// The tallest a box is drawn, and the least height that holds a label.
const BOX: f64 = 22.0;
const TEXT: f64 = 18.0;
/// How tall the foot of a box is that says something went wrong, and how narrow a box is all in its
/// colour.
const FOOT: f64 = 3.0;
const FOOT_FROM: f64 = 4.0;
/// The opacity of a part's fill in its driver's colour.
const PART: f64 = 0.18;

/// A recording's `[[decode]]` tables bound over it, for a render to draw their rows from
/// (`render_with`): one decode that a caller also finds a decoded item's span in.
pub struct Decode {
    pub(crate) running: Running,
    recipe: Recipe,
    /// The ids of the analyses that have no row.
    pub(crate) hidden: Vec<String>,
}

impl Decode {
    /// Binds `rec`'s `[[decode]]` tables through `registry`, but for those that don't bind
    /// (`left_out`), its forward pass not yet run; None where it has none, or its sidecar doesn't
    /// read. Given the `window` the render draws, the
    /// pass counts its items only there and its own width either side; without it, over the whole
    /// recording. The pass resolves the decoded item `citation` names as it runs, for `item`.
    pub fn bind(
        rec: &Arc<Recording>,
        registry: &Registry,
        window: Option<&Range<i64>>,
        citation: Option<&str>,
    ) -> Result<Option<Self>, Error> {
        let tables = match rec.analyses() {
            Ok((tables, _)) if !tables.is_empty() => tables,
            _ => return Ok(None),
        };
        let recipe = Recipe::from_tables(&tables).map_err(|e| Error::Decode(e.to_string()))?;
        let held = Arc::clone(rec);
        let open = move || -> Result<Arc<Recording>, BindFailure> { Ok(Arc::clone(&held)) };
        // One window: an overview's finest level counts it as the ladder would. A column at the
        // window's edge reaches past it, as do the spans a decode counts to choose how it draws.
        let options = DecodeOptions {
            ladders: false,
            tally_within: window.map(|w| {
                let width = w.end.saturating_sub(w.start);
                w.start.saturating_sub(width)..w.end.saturating_add(width)
            }),
            ..DecodeOptions::default()
        };
        let mut running = Running::bind(&open, registry, &recipe, &options)
            .map_err(|e| Error::Decode(e.to_string()))?;
        if let Some(c) = citation {
            running.watch(c);
        }
        let view = rec.stored_view().ok().flatten().unwrap_or_default();
        let mut decode = Decode {
            running,
            recipe,
            hidden: view.hidden_decoders,
        };
        decode.expect(view.expected, &view.expected_kinds);
        Ok(Some(decode))
    }

    /// The errors its reader expects, which no row marks: those that say one of `words`, and all of
    /// each of `kinds`, by its analysis's id and its name. Until it's told, those the recording's
    /// stored view lists.
    pub fn expect(&mut self, words: Vec<String>, kinds: &[(String, String)]) {
        let r = &mut self.running;
        for of in r.expected().to_vec() {
            r.expect(of, false);
        }
        let mut expected: Vec<Common> = words.into_iter().map(Common::Words).collect();
        for (analysis, kind) in kinds {
            let lane = (r.lanes.iter()).position(|l| r.host.name(l.id) == analysis);
            let kind = lane.and_then(|k| Some((k, r.lanes[k].schema.kind_id(kind)?)));
            expected.extend(kind.map(|(k, kind)| Common::Kind(k, kind)));
        }
        expected.into_iter().for_each(|of| r.expect(of, true));
    }

    /// Gives the analyses of these ids no row, but for one whose item a figure is of. Until it's told,
    /// those the recording's stored view hides have none.
    pub fn hide(&mut self, ids: Vec<String>) {
        self.hidden = ids;
    }

    /// The channels analysis `k` reads itself, in its ports' order.
    pub(crate) fn wires(&self, k: usize) -> Vec<usize> {
        let r = &self.running;
        let id = r.lanes[k].id;
        let (name, def) = (r.host.name(id), r.host.definition(id));
        wires(&self.recipe, name, def, |name| r.recording.channel(name))
    }

    /// The analysis and id of the decoded item that `id` names, an alias of one or its citation.
    pub(crate) fn cited(&self, id: &str) -> Option<(usize, Id)> {
        let alias = self.running.cites.iter().find(|c| c.alias.id == id);
        let citation = alias.map_or(id, |c| &c.alias.citation);
        self.running.find(citation).ok()
    }

    /// The id of each analysis that is bound.
    pub fn analyses(&self) -> impl Iterator<Item = &str> {
        let r = &self.running;
        r.lanes.iter().map(|l| r.host.name(l.id))
    }

    /// Why each analysis that isn't bound was left out: a render draws the rest, and its caller
    /// says these.
    pub fn left_out(&self) -> impl Iterator<Item = &str> {
        self.running.left_out()
    }

    /// The first analysis whose chain the decode record doesn't give whole, so that `run`
    /// decodes it from the recording's start; None where the record gives every one.
    pub fn from_start(&self) -> Option<&str> {
        let r = &self.running;
        (0..r.lanes.len())
            .find(|&k| !r.held(k))
            .map(|k| r.lanes[k].name.as_str())
    }

    /// Each decoder that broke a rule and was stopped before axis tick `to`, once `run` has run.
    pub fn stops(&self, to: i64) -> Vec<Stop> {
        let r = &self.running;
        let analyses = r.lanes.iter().map(|l| (l.id, l.map));
        let mut stops = recipe::stops(&r.host, analyses, r.recording.timebase(), |_| true);
        stops.retain(|s| s.at < to);
        stops
    }

    /// Runs the forward pass to its end.
    pub fn run(&mut self, cancel: &AtomicBool) -> Result<(), Error> {
        settle(&mut self.running, cancel)
    }

    /// Whether it was bound over `rec`.
    pub(crate) fn over(&self, rec: &Arc<Recording>) -> bool {
        Arc::ptr_eq(&self.running.recording, rec)
    }

    /// The span of the decoded item `id` names, a sidecar's alias of one or the citation `bind`
    /// was given, once `run` has run. Err where the decode found no item, and why.
    pub fn item(&self, id: &str) -> Result<(i64, Option<i64>), String> {
        let c = (self.running.cites.iter())
            .find(|c| c.alias.id == id)
            .ok_or("neither an alias of the sidecar's nor the citation asked for")?;
        match &c.state {
            Cited::Current { marker, .. } => Ok((marker.start, marker.end)),
            Cited::Pending(why) | Cited::Missing(why) => Err(why.clone()),
        }
    }
}

/// Steps the decode until nothing is left to do.
fn settle(running: &mut Running, cancel: &AtomicBool) -> Result<(), Error> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::View(escapement_tickwave_view::Error::Cancelled));
        }
        let did = (running.host.step()).map_err(|e| Error::Decode(running.unread_says(&e)))?;
        let moved = running.after_step();
        if !(did || moved) {
            return Ok(());
        }
    }
}

/// Columns a crowded row counts its items in, in axis ticks: a CSS px each over the window, the
/// first from a multiple of their width (plot.ts's `trackColumns`).
#[derive(Clone, Copy, Debug)]
struct Columns {
    x0: f64,
    per: f64,
    count: usize,
}

impl Columns {
    fn over(window: &Range<i64>, width: f64) -> Self {
        let per = (window.end - window.start) as f64 / width.max(1.0);
        let x0 = (window.start as f64 / per).floor() * per;
        Columns {
            x0,
            per,
            count: ((window.end as f64 - x0) / per).ceil().max(0.0) as usize,
        }
    }
}

/// A row of a crowded analysis: how many of its items start in each column and how many of those are
/// conditions.
struct Counted {
    row: usize,
    counts: Vec<u64>,
    marked: Vec<u64>,
}

/// Text at `x` in or beside a box, in the box's `ink` or in one of its own.
struct Said {
    x: f64,
    text: String,
    ink: &'static str,
}

/// An item as its row draws it, in CSS px: its box's left and right, its lane among the `of` that
/// share the row's height there (None where every lane its row may take holds one it overlaps),
/// whether it is a condition, whether something went wrong with it, what it says, and its parts. One
/// that is `joined` in a stretch draws only its parts.
struct Boxed {
    joined: bool,
    cut: bool,
    x0: f64,
    x1: f64,
    row: usize,
    lane: Option<usize>,
    of: usize,
    condition: bool,
    wrong: bool,
    said: Option<Said>,
    parts: Vec<Part>,
}

/// A stretch of a row's text in one box over its items, in CSS px: `cut` where its last item was cut
/// short, its lane among the `of` that share the row's height there, and from where to where the items lie
/// that are conditions, and those that something went wrong with.
struct Stretch {
    cut: bool,
    x0: f64,
    x1: f64,
    row: usize,
    lane: usize,
    of: usize,
    conditions: Vec<(f64, f64)>,
    wrong: Vec<(f64, f64)>,
    said: Option<Said>,
}

/// A spanned field in a bits row, in axis ticks: its driver, by its place among its decoder's
/// roles, what it tries to show, fullest first, and its sequence's elements, each its cell and
/// value, where every cell is wide enough to show one.
struct Part {
    start: f64,
    end: f64,
    role: Option<usize>,
    texts: [String; 3],
    elements: Option<Vec<(f64, f64, String)>>,
}

/// What an analysis's rows draw over the window.
pub(crate) struct Answer {
    /// Where its input was lost, in axis ticks, and all from where its decoder broke a rule and was
    /// stopped.
    lost: Vec<(i64, i64)>,
    /// Crowded: its rows' counts in `columns`.
    counted: Option<(Columns, Vec<Counted>)>,
    items: Vec<Boxed>,
    stretches: Vec<Stretch>,
    /// Where the row that stands for it is marked at its foot, in CSS px across: at the errors that
    /// happened to nothing in it, over what it has there, or at every one where it only counts.
    marks: Vec<(f64, f64)>,
}

impl Answer {
    /// How tall its row `row` is: `lead`, the one that stands for it.
    pub fn height(&self, row: usize, lead: bool) -> f64 {
        let one = if lead { DECODER } else { OTHER };
        let of = self.items.iter().filter(|b| b.row == row).map(|b| b.of);
        match of.max().unwrap_or(1) {
            1 => one,
            n => one.max(n as f64 * SHARED),
        }
    }

    /// Whether its row `row` draws nothing over the window.
    pub fn is_empty(&self, row: usize) -> bool {
        let mut counted = self.counted.iter().flat_map(|(_, rows)| rows);
        !self.items.iter().any(|b| b.row == row) && !counted.any(|c| c.row == row)
    }

    /// How tall a bits row is.
    pub const BITS: f64 = OTHER;
}

impl Decode {
    /// The sidecar's aliases of decoded items, each as the decode resolved it.
    pub(crate) fn aliases(&self) -> Vec<Aliased> {
        self.running.aliased()
    }

    /// Has it read `window`, drawn `width` px wide, as a view asks for the one it shows.
    pub(crate) fn read(
        &mut self,
        window: &Range<i64>,
        width: f64,
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        let tb = self.running.recording.timebase();
        let asked = Asked {
            window: window.clone(),
            width: width as f32,
            per_second: tb.num() as f64 / tb.den() as f64,
        };
        self.running.ask(&asked).map_err(Error::Decode)?;
        settle(&mut self.running, cancel)
    }

    /// What each analysis draws over `v`'s window.
    pub(crate) fn answers(
        &mut self,
        v: &View,
        text: &Text,
        cancel: &AtomicBool,
    ) -> Result<Vec<Answer>, Error> {
        let (window, width) = (v.window.clone(), v.layout.right - v.layout.left);
        self.read(&window, width, cancel)?;
        let r = &self.running;
        let crowded = (0..r.lanes.len()).any(|k| {
            let fails = r.lanes[k].schema.kinds.iter().any(|kind| kind.error);
            fails && r.source(k, &window).counted(&window, width as f32)
        });
        if crowded {
            self.running.find_errors_in(window);
            settle(&mut self.running, cancel)?;
        }
        let bit = text.bit(Face::Figures, (LABEL_PX - 1.0) as f32);
        Ok((0..self.running.lanes.len())
            .map(|k| self.answer(k, v, text, bit))
            .collect())
    }

    fn answer(&self, k: usize, v: &View, text: &Text, bit: f64) -> Answer {
        let r = &self.running;
        let lane = &r.lanes[k];
        let window = v.window;
        let width = v.layout.right - v.layout.left;
        let src = r.source(k, window);
        let map = lane.map;
        let axis = |t: Tick| map.axis_saturating(t);
        let lost = (src.lost.iter())
            .map(|s| (axis(s.start), axis(s.end)))
            .chain(src.stopped.map(|s| (axis(s.at), i64::MAX)))
            .collect();
        let (_, rows) = lane.schema.layout();
        let mut counts = None;
        // Its summaries, where the others are only counted, or all that meet the window.
        let (store, meeting): (_, Vec<&Item>) = match src.counted(window, width as f32) {
            true => {
                let store = r.summaries_of(k).map(|s| s.items());
                let reach = r.summary_reach(k);
                let settled = src.settled;
                let drawn = store.map(|s| {
                    summary_rows(&lane.schema, s, &reach, &map, window, width as f32, settled)
                });
                let drawn = drawn.unwrap_or_default();
                let columns = Columns::over(window, width);
                let counted = counted(&src, &lane.schema, &drawn.rows, columns);
                counts = Some((columns, counted));
                (store.unwrap_or(src.items), drawn.items)
            }
            false => {
                let meeting = src.density.meeting(src.items, &map, window, src.settled);
                (src.items, meeting.collect())
            }
        };
        let counts_row = |row| {
            let mut rows = counts.iter().flat_map(|(_, rows): &(_, Vec<Counted>)| rows);
            rows.any(|c| c.row == row)
        };
        let lead = lane.schema.lead;
        let (mut placed, over) = self.placed(k, &src, &meeting, &rows);
        let mut marks: Vec<(f64, f64)> = (over.iter())
            .map(|&(start, end)| {
                let x0 = v.x(start).max(v.layout.left);
                (x0, v.x(end).min(v.layout.right).max(x0 + FOOT))
            })
            .collect();
        if counts_row(lead)
            && let Some(errors) = r.search(SearchFor::Errors)
        {
            let own = errors.rows(None).filter_map(|hit| match hit {
                Hit::Item(lane, found) if lane == k => Some(axis(found.start)),
                _ => None,
            });
            let own = own.filter(|t| window.contains(t));
            marks.extend(own.map(|t| {
                let x = v.x(t as f64).round();
                (x - 1.0, x - 1.0 + FOOT)
            }));
            marks.dedup();
        }
        let scale = Scale {
            v,
            text,
            per: (window.end - window.start) as f64 / width,
            bit,
        };
        let stretches = scale.stretches(&lane.schema, &mut placed);
        let items = (placed.iter())
            .map(|p| scale.boxed(lane, (store, src.items), p, !counts_row(p.row)))
            .collect();
        Answer {
            lost,
            counted: counts,
            items,
            stretches,
            marks,
        }
    }

    /// `items` of analysis `k` where its `rows` draw them, each row's lanes given; and from where to
    /// where the errors go that happened to nothing in the row that stands for it, but lie over
    /// something there: the others are among its items.
    fn placed<'a>(
        &self,
        k: usize,
        src: &Source<'a>,
        items: &[&'a Item],
        rows: &[Range<usize>],
    ) -> (Vec<Placed<'a>>, Vec<(f64, f64)>) {
        let r = &self.running;
        let schema = &r.lanes[k].schema;
        let axis = |t: Tick| r.lanes[k].map.axis_saturating(t) as f64;
        let span = |i: &Item| (axis(i.start), axis(i.end.unwrap_or(src.settled)));
        let is_error = |i: &Item| r.is_error(k, src.items, i);
        let wrong = wrong(schema, src.items, schema.lead, is_error);
        let mut laid = Lanes::new(schema.layout().0, rows);
        let ticked: Vec<_> = (items.iter())
            .map(|&i| (i.id, span(i).0, span(i).1))
            .collect();
        let mut kept = Kept::default();
        let lanes = kept.lay(&mut laid, &ticked, src.provisional).to_vec();
        let mut placed: Vec<Placed> = (items.iter().zip(lanes))
            .map(|(&item, lane)| Placed {
                item,
                row: schema.kind(item.id.kind).map_or(0, |kind| kind.row),
                span: span(item),
                lane: lane.map(|lane| lane - laid.row(item.id.kind).start),
                of: 1,
                next: f64::INFINITY,
                joined: false,
                wrong: match wrong.items.get(&item.id).and_then(|id| src.items.get(id)) {
                    Some(error) => Went::By(error),
                    None if is_error(item) => Went::Itself,
                    None => Went::Well,
                },
            })
            .collect();
        let apart = items.iter().filter(|i| wrong.apart.contains(&i.id));
        let mut over = vec![];
        for &item in apart {
            let (start, end) = span(item);
            let under = |p: &Placed| {
                p.row == schema.lead && p.item.id != item.id && p.span.0 < end && start < p.span.1
            };
            if placed.iter().any(under) {
                over.push((start, end));
                continue;
            }
            placed.push(Placed {
                item,
                row: schema.lead,
                span: (start, end),
                lane: Some(0),
                of: 1,
                next: f64::INFINITY,
                joined: false,
                wrong: Went::Apart,
            });
        }
        share(&mut placed);
        (placed, over)
    }
}

/// What went wrong with an item.
#[derive(Clone, Copy)]
enum Went<'a> {
    Well,
    /// It is an error.
    Itself,
    /// It is an error of another row, drawn in the one that stands for its decoder.
    Apart,
    /// This error happened to it.
    By(&'a Item),
}

/// An item where its row draws it, before it has a size: from where to where in axis ticks, its lane
/// among the `of` that share the row's height there, where the row's next one starts, and whether it is
/// in a stretch of the row's text.
struct Placed<'a> {
    item: &'a Item,
    row: usize,
    span: (f64, f64),
    lane: Option<usize>,
    of: usize,
    next: f64,
    joined: bool,
    wrong: Went<'a>,
}

/// Has the items that overlap, with those they overlap in turn, share their row's height
/// (decoded.ts's `sharedOf`). Leaves them by their rows, in order of time.
fn share(items: &mut [Placed]) {
    items.sort_by(|a, b| a.row.cmp(&b.row).then(a.span.0.total_cmp(&b.span.0)));
    let mut from = 0;
    while from < items.len() {
        let row = items[from].row;
        let (mut to, mut end, mut lanes) = (from, f64::NEG_INFINITY, 1);
        while let Some(p) = items.get(to)
            && p.row == row
            && (to == from || p.span.0 < end)
        {
            end = end.max(p.span.1);
            lanes = lanes.max(p.lane.map_or(1, |lane| lane + 1));
            to += 1;
        }
        for i in from..to {
            let next = items.get(i + 1).filter(|p| p.row == row);
            let next = next.map_or(f64::INFINITY, |p| p.span.0);
            (items[i].of, items[i].next) = (lanes, next);
        }
        from = to;
    }
}

/// What an item is given its size by: the window over the plot, the text, a CSS px's ticks, and the
/// least width a bit takes to show.
struct Scale<'a> {
    v: &'a View<'a>,
    text: &'a Text,
    per: f64,
    bit: f64,
}

impl Scale<'_> {
    /// How wide `text` is in a box.
    fn width(&self, text: &str) -> f32 {
        self.text.width(Face::Text400, LABEL_PX as f32, text)
    }

    /// From where to where the box of `p` goes in the plot, and whether it was cut short in sight.
    fn across(&self, p: &Placed) -> (f64, f64, bool) {
        let (v, l) = (self.v, self.v.layout);
        let x0 = v.x(p.span.0).max(l.left);
        let x1 = v.x(p.span.1).min(l.right).max(x0 + 1.0);
        (x0, x1, p.item.cut.is_some() && v.x(p.span.1) <= l.right)
    }

    /// The room for words in a box from `x0` to `x1`, less what the mark of one `cut` short takes.
    fn room(&self, (x0, x1, cut): (f64, f64, bool)) -> f64 {
        let mark = if cut {
            f64::from(self.width("/")) + PAD
        } else {
            0.0
        };
        x1 - x0 - 2.0 * PAD - mark
    }

    /// The stretches of text that rows of `placed` say in place of their items' own words, each of which
    /// is then `joined`. What ends as the window starts is in none, so it goes from those rows.
    fn stretches(&self, schema: &Schema, placed: &mut Vec<Placed>) -> Vec<Stretch> {
        let wide = |p: &Placed| (p.item.id.kind, (p.span.1 - p.span.0) / self.per);
        let least = || f64::from(self.width(SAID_WIDEST)) + 2.0 * PAD;
        let rows = rows_said(schema, placed.iter().map(wide), least);
        let from = self.v.window.start as f64;
        placed.retain(|p| p.span.1 > from || !rows.contains(&p.row));
        let mut lanes: BTreeMap<(usize, usize), Vec<&mut Placed>> = BTreeMap::new();
        for p in placed.iter_mut().filter(|p| rows.contains(&p.row)) {
            if let Some(lane) = p.lane {
                lanes.entry((p.row, lane)).or_default().push(p);
            }
        }
        let mut out = vec![];
        for (at, mut on) in lanes {
            let items: Vec<_> = (on.iter().map(|p| (p.item, p.span.0..p.span.1))).collect();
            for said in said_in_row(schema, &items, SAID_APART * self.per) {
                let of = &mut on[said.items];
                of.iter_mut().for_each(|p| p.joined = true);
                out.push(self.stretch(at, of, &said.text));
            }
        }
        out
    }

    /// The stretch `text` of the items `of` on `lane` of `row`.
    fn stretch(&self, (row, lane): (usize, usize), of: &[&mut Placed], text: &str) -> Stretch {
        let last = &of[of.len() - 1];
        let (x0, ..) = self.across(of[0]);
        let (_, x1, cut) = self.across(last);
        let room = self.room((x0, x1, cut));
        let end = self.v.x(last.next).min(self.v.layout.right);
        let past = end - x1 - 2.0 * PAD;
        let wide = f64::from(self.width(text));
        let said = match wide > room && wide <= past {
            true => Some((x1 + PAD, text.to_owned(), "ink-2")),
            false => {
                (elide(text, room as f32, 1, |t| self.width(t))).map(|text| (x0 + PAD, text, "ink"))
            }
        };
        // Those less than a px apart as one, for no seam to show between them.
        let runs = |which: &dyn Fn(&Placed) -> bool| {
            let mut runs: Vec<(f64, f64)> = vec![];
            for (x0, x1, _) in of.iter().filter(|p| which(p)).map(|p| self.across(p)) {
                match runs.last_mut() {
                    Some(run) if run.1 + 1.0 > x0 => run.1 = x1,
                    _ => runs.push((x0, x1)),
                }
            }
            runs
        };
        Stretch {
            cut,
            x0,
            x1,
            row,
            lane,
            of: of.iter().map(|p| p.of).max().unwrap_or(1),
            conditions: runs(&|p| condition(p.item)),
            wrong: runs(&|p| !matches!(p.wrong, Went::Well)),
            said: said.map(|(x, text, ink)| Said { x, text, ink }),
        }
    }

    /// `p` of `lane` as a box, labelled by `store`, the errors among `errors`; where it is too narrow
    /// for its words, those go `beside` it, up to the next. None are looked for where it's `joined`.
    fn boxed(
        &self,
        lane: &Lane,
        (store, errors): (&BTreeMap<Id, Item>, &BTreeMap<Id, Item>),
        p: &Placed,
        beside: bool,
    ) -> Boxed {
        let (v, l) = (self.v, self.v.layout);
        let (schema, labels) = (&lane.schema, &lane.labels);
        let item = p.item;
        let (x0, x1, cut) = self.across(p);
        let words: Vec<String> = match p.wrong {
            _ if p.joined => vec![],
            Went::By(error) => {
                let both = format!(
                    "{}: {}",
                    heading(schema, labels, store, item),
                    heading(schema, labels, errors, error)
                );
                (std::iter::once(both))
                    .chain(candidates(schema, labels, errors, error))
                    .chain(candidates(schema, labels, store, item))
                    .collect()
            }
            _ => candidates(schema, labels, store, item).collect(),
        };
        let wrong = !matches!(p.wrong, Went::Well);
        let condition = condition(item);
        let fitting = |room: f64| {
            let words = words.iter().filter(|_| room > 0.0).cloned();
            first_fitting(words, room as f32, |s| s, |s| self.width(s))
        };
        let past = v.x(p.next).min(l.right) - x1 - 2.0 * PAD;
        let ink = |plain| if wrong { "fault-ink" } else { plain };
        let said = match fitting(self.room((x0, x1, cut))) {
            Some(text) => Some(Said {
                x: x0 + PAD,
                text,
                ink: ink("ink"),
            }),
            None => fitting(past).filter(|_| beside).map(|text| Said {
                x: x1 + PAD,
                text,
                ink: ink(if condition { "attention-ink" } else { "ink-2" }),
            }),
        };
        // An error of another row has its bits there.
        let mut parts = match (lane.reads, p.wrong) {
            (Some(_), _) | (_, Went::Apart) => vec![],
            _ => parts_of(schema, &lane.map, item, self.per, self.bit),
        };
        parts.retain(|p| v.x(p.end) >= l.left && v.x(p.start) <= l.right);
        Boxed {
            joined: p.joined,
            cut,
            x0,
            x1,
            row: p.row,
            lane: p.lane,
            of: p.of,
            condition,
            wrong,
            said,
            parts,
        }
    }
}

/// How many of each row's items start in each of `columns`, and how many of those are conditions,
/// but for the rows numbered in `apart`, which draw their items; a row with nothing in the window
/// left out.
fn counted(src: &Source<'_>, schema: &Schema, apart: &[usize], columns: Columns) -> Vec<Counted> {
    let d = src.density;
    let mut out = vec![];
    for (r, &n) in d.rows().iter().enumerate() {
        if apart.contains(&n) {
            continue;
        }
        let scale = d.row_scale(r, columns.per);
        if !schema.kinds.iter().any(|k| k.row == n) {
            continue;
        }
        let (mut counts, mut marked) = (vec![], vec![]);
        for c in 0..columns.count {
            let x0 = columns.x0 + c as f64 * columns.per;
            let a = x0.floor() as i64;
            let b = ((x0 + columns.per).floor() as i64).max(a + 1);
            let (n, m) = d.row_count(r, scale, a, b);
            counts.push(n);
            marked.push(m);
        }
        if counts.iter().chain(&marked).any(|&n| n > 0) {
            out.push(Counted {
                row: n,
                counts,
                marked,
            });
        }
    }
    out
}

/// `item`'s spanned fields as a bits row draws them, `per` ticks a CSS px: a sequence's elements
/// where every cell is at least `bit` CSS px wide (decode-wasm's `parts_of`).
fn parts_of(
    schema: &Schema,
    map: &escapement_tickwave_view::format::mapping::Mapping,
    item: &Item,
    per: f64,
    bit: f64,
) -> Vec<Part> {
    let axis = |t: Tick| map.axis_saturating(t) as f64;
    let kind = schema.kind(item.id.kind);
    (item.fields.iter())
        .filter_map(|f| {
            let span = f.span?;
            let role = (f.driver)
                .map(|d| usize::from(d.0))
                .filter(|&d| d < schema.roles.len());
            let name = kind.and_then(|k| k.fields.get(usize::from(f.field.0)).map(|d| &d.name));
            let seq = kind.and_then(|k| {
                (k.sequences.iter().enumerate())
                    .find(|(_, q)| Some(&q.name) == name)
                    .map(|(i, q)| (SeqId(i as u16), &q.element))
            });
            let elements = seq.map_or(&[][..], |(q, _)| item.seq(q));
            let of = seq.map_or(&ElementType::Bit, |(_, of)| of);
            let cell = bit * f64::from(of.digits(elements));
            let shown = every_cell(elements, map, |w| w / per >= cell).then(|| {
                (elements.iter())
                    .map(|e| (axis(e.cell.start), axis(e.cell.end), of.figure(e.value)))
                    .collect()
            });
            Some(Part {
                start: axis(span.start),
                end: axis(span.end),
                role,
                texts: part_texts(schema, item, f),
                elements: shown,
            })
        })
        .collect()
}

/// The sidecar's roles, then each role of `lanes`' decoders it doesn't declare, in their order
/// (plot.ts's `#rolesWithDecoded`): the roles a part's colour is looked up among.
pub(crate) fn roles(declared: Vec<Role>, lanes: &[Lane]) -> Vec<Role> {
    let mut roles = declared;
    for name in lanes.iter().flat_map(|l| &l.schema.roles) {
        if !roles.iter().any(|r| r.name == **name) {
            roles.push(Role {
                name: name.to_string(),
                label: name.to_string(),
                colour: None,
                weight: 0.0,
                dash: None,
            });
        }
    }
    roles
}

/// Where an analysis's rows lie, each its top and height: by its schema's rows, and by its bits rows.
#[derive(Default)]
pub(crate) struct Places {
    pub rows: Vec<Option<(f64, f64)>>,
    pub bits: Vec<Option<(f64, f64)>>,
}

impl Places {
    fn row(&self, row: usize) -> Option<(f64, f64)> {
        self.rows.get(row).copied().flatten()
    }

    fn bits(&self, bits: usize) -> Option<(f64, f64)> {
        self.bits.get(bits).copied().flatten()
    }

    /// Every row's top and height.
    fn all(&self) -> impl Iterator<Item = (f64, f64)> {
        self.rows.iter().chain(&self.bits).flatten().copied()
    }
}

/// What the drawing of an analysis's rows goes by: the text, the window over the plot, the analysis's
/// schema, and its rows' places; `driver` gives the paint of a role of its decoder, by its place there.
pub(crate) struct Draw<'a> {
    pub text: &'a Text,
    pub v: &'a View<'a>,
    pub schema: &'a Schema,
    pub places: &'a Places,
    pub driver: &'a dyn Fn(usize) -> Option<Paint>,
    pub timebase: Ratio,
    pub s: f64,
}

impl Draw<'_> {
    /// Draws `answer`: over the plot its counts or its items, and its lost input washed across every
    /// row.
    pub fn answer(&self, answer: &Answer, out: &mut Vec<Drawn>) {
        let (l, s) = (self.v.layout, self.s);
        let mut drawn = Vec::new();
        if let Some((columns, rows)) = &answer.counted {
            self.density(*columns, rows, &mut drawn);
        }
        self.items(&answer.items, &answer.stretches, &mut drawn);
        if let Some((top, height)) = self.places.row(self.schema.lead) {
            let (_, foot) = within((top, height), 0, 1);
            drawn
                .extend((answer.marks.iter()).map(|&(x0, x1)| {
                    self.fill(x0, foot - 1.0 - FOOT, x1 - x0, FOOT, "fault-fill")
                }));
        }
        for &(from, to) in &answer.lost {
            let x0 = self.v.x(from as f64).max(l.left);
            let x1 = self.v.x(to as f64).min(l.right);
            if x1 <= x0 {
                continue;
            }
            drawn.extend(self.places.all().map(|(top, height)| Drawn::Rect {
                x: x0 * s,
                y: top * s,
                w: (x1 - x0).max(1.0) * s,
                h: height * s,
                paint: Paint::Role("ink"),
                alpha: WASH,
            }));
        }
        if drawn.is_empty() {
            return;
        }
        let row = |(top, height)| (l.left * s, top * s, (l.right - l.left) * s, height * s);
        out.push(Drawn::Clip {
            rects: self.places.all().map(row).collect(),
            items: drawn,
        });
    }

    fn fill(&self, x: f64, y: f64, w: f64, h: f64, ink: &'static str) -> Drawn {
        let s = self.s;
        Drawn::Rect {
            x: x * s,
            y: y * s,
            w: w * s,
            h: h * s,
            paint: Paint::Role(ink),
            alpha: 1.0,
        }
    }

    /// Where the parts of the items in row `row` are drawn.
    fn bits(&self, row: usize) -> Option<(f64, f64)> {
        self.places.bits(self.schema.bits_row(row)?)
    }

    /// Where each counted row's items start: each column where any does filled to the row's height at
    /// the band's opacity for their rate, and a mark along the row's top where any is a condition; and
    /// in each bits row, where the items start whose parts it draws.
    fn density(&self, c: Columns, rows: &[Counted], out: &mut Vec<Drawn>) {
        let (l, s) = (self.v.layout, self.s);
        let span = |i: usize| {
            let x0 = self.v.x(c.x0 + i as f64 * c.per);
            let x1 = self.v.x(c.x0 + (i + 1) as f64 * c.per).max(x0 + 1.0);
            (x1 >= l.left && x0 <= l.right).then_some((x0, x1))
        };
        let fill = |n: u64, (x0, x1): (f64, f64), (top, height): (f64, f64)| Drawn::Rect {
            x: x0 * s,
            y: (top + PAD) * s,
            w: (x1 - x0) * s,
            h: (height - 2.0 * PAD) * s,
            paint: Paint::Role("ink"),
            alpha: shade::band(shade::rate(n as f64, c.per, self.timebase)),
        };
        let mut parts = vec![vec![0u64; c.count]; self.places.bits.len()];
        for r in rows {
            let place = self.places.row(r.row);
            let bits = self.schema.bits_row(r.row);
            for (i, (&n, &marked)) in r.counts.iter().zip(&r.marked).enumerate() {
                if let Some(p) = bits.and_then(|b| parts.get_mut(b)?.get_mut(i)) {
                    *p += n;
                }
                let (Some(x), Some(place)) = (span(i), place) else {
                    continue;
                };
                if n > 0 {
                    out.push(fill(n, x, place));
                }
                if marked > 0 {
                    out.push(self.fill(x.0, place.0, x.1 - x.0, PAD, "attention-ink"));
                }
            }
        }
        for (b, counts) in parts.iter().enumerate() {
            let Some(place) = self.places.bits(b) else {
                continue;
            };
            let counted = counts.iter().enumerate().filter(|(_, n)| **n > 0);
            out.extend(counted.filter_map(|(i, &n)| Some(fill(n, span(i)?, place))));
        }
    }

    /// The items: boxes outlined in the second ink, a condition in the attention ink, each with what
    /// it says; along the foot of one that something went wrong with, the fault's colour; an item no
    /// lane holds an overflow mark over its row; and in their bits rows their spanned fields. And the
    /// boxes of `stretches`, for the items joined in them. Fills first, then outlines, then text, as the
    /// web view batches them.
    fn items(&self, items: &[Boxed], stretches: &[Stretch], out: &mut Vec<Drawn>) {
        let mut layers = Layers::default();
        for item in items {
            if let Some(place) = self.bits(item.row)
                && item.lane.is_some()
            {
                item.parts
                    .iter()
                    .for_each(|part| self.part(part, place.0, &mut layers));
            }
            let Some(place) = self.places.row(item.row).filter(|_| !item.joined) else {
                continue;
            };
            let Some(lane) = item.lane else {
                let mark = self.fill(item.x0.round(), place.0, 1.0, PAD, "attention-ink");
                layers.fills.push(mark);
                continue;
            };
            self.boxed(item, within(place, lane, item.of), &mut layers);
        }
        for s in stretches {
            if let Some(place) = self.places.row(s.row) {
                self.stretch(s, within(place, s.lane, s.of), &mut layers);
            }
        }
        out.extend(layers.fills);
        out.extend(layers.outlines);
        out.extend(layers.texts);
    }

    /// `item`'s box, from `y0` to `y1`.
    fn boxed(&self, item: &Boxed, (y0, y1): (f64, f64), layers: &mut Layers) {
        let (x0, x1) = (item.x0, item.x1);
        let narrow = x1 - x0 < FOOT_FROM;
        let ink = match (item.wrong && narrow, item.condition) {
            (true, _) => "fault-fill",
            (_, true) => "attention-ink",
            _ => "ink-2",
        };
        if item.wrong {
            let top = if narrow { y0 } else { y1 - 1.0 - FOOT };
            let height = if narrow { y1 - y0 } else { FOOT };
            let foot = self.fill(x0, top, x1 - x0, height, "fault-fill");
            layers.fills.push(foot);
        }
        self.frame((x0, x1, item.cut), (y0, y1), ink, layers);
        self.said(item.said.as_ref(), (y0, y1), layers);
    }

    /// `of`'s box from `y0` to `y1`, with a foot under what went wrong, its own top and bottom edges in
    /// the attention ink over a condition, and its words.
    fn stretch(&self, of: &Stretch, (y0, y1): (f64, f64), layers: &mut Layers) {
        let feet = of.wrong.iter();
        let feet =
            feet.map(|&(x0, x1)| self.fill(x0, y1 - 1.0 - FOOT, x1 - x0, FOOT, "fault-fill"));
        layers.fills.extend(feet);
        self.frame((of.x0, of.x1, of.cut), (y0, y1), "ink-2", layers);
        for &(x0, x1) in &of.conditions {
            let edges = [y0, y1 - 1.0].map(|y| self.fill(x0, y, x1 - x0, 1.0, "attention-ink"));
            layers.outlines.extend(edges);
        }
        self.said(of.said.as_ref(), (y0, y1), layers);
    }

    /// The outline of a box, open at its right with a "/" there where it is of something `cut` short.
    fn frame(
        &self,
        (x0, x1, cut): (f64, f64, bool),
        (y0, y1): (f64, f64),
        ink: &'static str,
        layers: &mut Layers,
    ) {
        let (s, mid) = (self.s, (y0 + y1) / 2.0);
        if cut {
            let (left, right) = ((x0 + 0.5) * s, (x1 - 0.5) * s);
            let (top, bottom) = ((y0 + 0.5) * s, (y1 - 0.5) * s);
            layers.outlines.push(Drawn::Path {
                runs: vec![vec![
                    (right, (mid - PAD) * s),
                    (right, top),
                    (left, top),
                    (left, bottom),
                    (right, bottom),
                    (right, (mid + PAD) * s),
                ]],
                width: s,
                paint: Paint::Role(ink),
                dash: None,
            });
            let w = f64::from(self.text.width(Face::Text400, LABEL_PX as f32, "/"));
            if w <= x1 - x0 - 2.0 * PAD {
                self.put(Face::Text400, (x1 - PAD - w, mid + 4.0), "/", "ink", layers);
            }
        } else {
            layers.outlines.push(self.outline((x0, x1), (y0, y1), ink));
        }
    }

    /// What a box from `y0` to `y1` says, where it's tall enough for words.
    fn said(&self, said: Option<&Said>, (y0, y1): (f64, f64), layers: &mut Layers) {
        if let Some(said) = said.filter(|_| y1 - y0 >= TEXT) {
            let at = (said.x, (y0 + y1) / 2.0 + 4.0);
            self.put(Face::Text400, at, &said.text, said.ink, layers);
        }
    }

    /// `part` in the bits row at `top`: filled in its driver's colour, with its value or its bits.
    fn part(&self, part: &Part, top: f64, layers: &mut Layers) {
        let (l, s) = (self.v.layout, self.s);
        let (y0, y1) = (top + PAD, top + OTHER - PAD);
        let (from, to) = (self.v.x(part.start), self.v.x(part.end));
        let (x0, x1) = (from.max(l.left), to.min(l.right));
        if let Some(paint) = part.role.and_then(self.driver) {
            layers.fills.push(Drawn::Rect {
                x: x0 * s,
                y: y0 * s,
                w: (x1 - x0) * s,
                h: (y1 - y0) * s,
                paint,
                alpha: PART,
            });
        }
        let outline = self.outline((x0, x1), (y0, y1), "ink-2");
        layers.outlines.push(outline);
        let mid = (y0 + y1) / 2.0 + 4.0;
        let width = |t: &str| self.text.width(Face::Figures, FIGURES as f32, t);
        if let Some(elements) = &part.elements {
            // Its bits: each cell's start ticked, its value in the cell's middle.
            for (start, end, value) in elements {
                let (from, to) = (self.v.x(*start), self.v.x(*end));
                if to < l.left || from > l.right {
                    continue;
                }
                let tick = self.fill(from.round(), y1 - 4.0, 1.0, 4.0, "ink");
                layers.fills.push(tick);
                let x = (from + to) / 2.0 - f64::from(width(value)) / 2.0;
                self.put(Face::Figures, (x, mid), value, "ink", layers);
            }
            return;
        }
        let room = x1 - x0 - 2.0 * PAD;
        let shown = part.texts.iter().filter(|t| room > 0.0 && !t.is_empty());
        let shown = shown.cloned();
        if let Some(t) = first_fitting(shown, room as f32, |t| t, |t| width(t)) {
            self.put(Face::Figures, (x0 + PAD, mid), &t, "ink-2", layers);
        }
    }

    /// The outline of a rect, inside it, as a canvas strokes it inset by half its width.
    fn outline(&self, (x0, x1): (f64, f64), (y0, y1): (f64, f64), ink: &'static str) -> Drawn {
        let s = self.s;
        let paint = Paint::Role(ink);
        let (x, y) = ((x0 + 0.5) * s, (y0 + 0.5) * s);
        let (w, h) = ((x1 - x0 - 1.0).max(0.0) * s, (y1 - y0 - 1.0).max(0.0) * s);
        match w > 0.0 && h > 0.0 {
            true => Drawn::Outline {
                x,
                y,
                w,
                h,
                width: s,
                paint,
            },
            // A canvas strokes a rect of no width as a line; SVG draws no such rect.
            false => Drawn::Path {
                runs: vec![vec![(x, y), (x + w, y + h)]],
                width: s,
                paint,
                dash: None,
            },
        }
    }

    fn put(&self, face: Face, (x, y): (f64, f64), t: &str, ink: &'static str, to: &mut Layers) {
        let size = if face == Face::Figures {
            FIGURES
        } else {
            LABEL_PX
        };
        self.text.draw(face, t);
        to.texts.push(Drawn::Text {
            x: x * self.s,
            y: y * self.s,
            face,
            size: size * self.s,
            paint: Paint::Role(ink),
            text: t.to_owned(),
            squeeze: None,
        });
    }
}

/// The size a part's value and bits are written in, in CSS px.
const FIGURES: f64 = LABEL_PX - 1.0;

#[derive(Default)]
struct Layers {
    fills: Vec<Drawn>,
    outlines: Vec<Drawn>,
    texts: Vec<Drawn>,
}

/// From where to where a row at `(top, height)` draws lane `lane` of the `of` its height is shared
/// among (decoded.ts's `share`).
fn within((top, height): (f64, f64), lane: usize, of: usize) -> (f64, f64) {
    let each = height / of as f64;
    let pad = PAD
        .min((each - TEXT) / 2.0)
        .max((each - BOX) / 2.0)
        .max(1.0);
    let from = top + lane as f64 * each;
    ((from + pad).round(), (from + each - pad).round())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plot::Layout;
    use escapement_tickwave_decode::{Cause, Field, KindId, Status, Value};
    use escapement_tickwave_decoders::uart::{self, BYTE, CHAR, DATA, FRAMING};

    fn item(at: i64) -> Item {
        Item::new(Id::new(KindId(0), at), at)
    }

    fn placed(item: &Item, row: usize, span: (f64, f64), lane: Option<usize>) -> Placed<'_> {
        Placed {
            item,
            row,
            span,
            lane,
            of: 1,
            next: f64::INFINITY,
            joined: false,
            wrong: Went::Well,
        }
    }

    /// Those that overlap, and those they overlap in turn, share one count. One that only begins
    /// where another ends has the row for itself, and another row's change nothing.
    #[test]
    fn items_share_a_rows_height_with_what_they_overlap() {
        let one = item(0);
        let at = |row, span, lane| placed(&one, row, span, lane);
        let mut items = [
            at(1, (0.0, 100.0), Some(0)),
            at(0, (50.0, 60.0), Some(0)),
            at(0, (0.0, 20.0), Some(0)),
            at(0, (10.0, 40.0), Some(1)),
            at(0, (30.0, 50.0), Some(0)),
        ];
        share(&mut items);
        let shared = items.map(|p| (p.row, p.span.0, p.of, p.next));
        let far = f64::INFINITY;
        assert_eq!(
            shared,
            [
                (0, 0.0, 2, 10.0),
                (0, 10.0, 2, 30.0),
                (0, 30.0, 2, 50.0),
                (0, 50.0, 1, far),
                (1, 0.0, 1, far)
            ]
        );
    }

    /// A box is at most 22 px, and one of two that share a row holds its label.
    #[test]
    fn a_box_takes_its_share_of_its_row() {
        assert_eq!(within((100.0, DECODER), 0, 1), (105.0, 127.0));
        assert_eq!(within((100.0, OTHER), 0, 1), (103.0, 121.0));
        let two = [0, 1].map(|lane| within((100.0, 2.0 * SHARED), lane, 2));
        assert_eq!(two, [(101.0, 119.0), (121.0, 139.0)]);
        assert!(two.iter().all(|(y0, y1)| y1 - y0 >= TEXT));
    }

    /// An item every lane of its row is taken from (`present::Lanes::place` gives it none): a mark
    /// a px wide and `PAD` deep over its row, in the attention ink, and no box. No fixture here
    /// crowds a row so, so the item is given.
    #[test]
    fn an_item_no_lane_holds_is_marked_over_its_row() {
        let text = Text::default();
        let layout = Layout::across(400.0, 40.0).listed(0.0, 0.0, std::iter::once(DECODER));
        let registry = escapement_tickwave_decoders::recipe::registry();
        let schema = &registry.find("swd", 1).unwrap().definition().schema;
        let window = 0..1000;
        let v = View {
            layout: &layout,
            window: &window,
        };
        let draw = Draw {
            text: &text,
            v: &v,
            schema,
            places: &Places {
                rows: vec![Some(layout.rows[0])],
                bits: vec![],
            },
            driver: &|_| None,
            timebase: Ratio::ONE,
            s: 2.0,
        };
        let boxed = |lane| Boxed {
            joined: false,
            cut: false,
            x0: 100.4,
            x1: 150.0,
            row: 0,
            lane,
            of: 1,
            condition: false,
            wrong: false,
            said: None,
            parts: vec![],
        };
        let mut out = vec![];
        draw.items(&[boxed(Some(0)), boxed(None)], &[], &mut out);
        let mark = draw.fill(100.0, layout.rows[0].0, 1.0, PAD, "attention-ink");
        assert_eq!(out[0], mark, "fills come before outlines");
        assert!(matches!(out[1..], [Drawn::Outline { .. }]), "{out:?}");
    }

    /// How many ticks a CSS px takes in what `stretches` answers: enough that no place is rounded away.
    const TICKS: f64 = 100.0;

    /// A UART's bytes that send `text` back to back from `x` on, each `wide` px.
    fn sent(text: &str, x: f64, wide: f64) -> Vec<Item> {
        let starts = (0..).map(|n| x + f64::from(n) * wide);
        (text.bytes().zip(starts))
            .map(|(byte, x)| {
                let tick = |x: f64| (x * TICKS).round() as i64;
                let mut item = Item::new(Id::new(BYTE, tick(x)), tick(x));
                item.end = Some(tick(x + wide));
                let (value, bits) = (byte.into(), 8);
                item.fields = vec![
                    Field::new(DATA, Value::Word { value, bits }),
                    Field::new(CHAR, Value::Text(char::from(byte).into())),
                ];
                item
            })
            .collect()
    }

    /// The stretches a UART's row says of `items` from the px `from` on, those in `wrong` with an error,
    /// their places in px from the plot's left.
    fn stretches(items: &[Item], from: f64, wrong: &[usize]) -> Vec<Stretch> {
        let text = Text::default();
        let layout = Layout::across(700.0, 40.0);
        let width = layout.right - layout.left;
        let window = (from * TICKS) as i64..((from + width) * TICKS) as i64;
        let v = View {
            layout: &layout,
            window: &window,
        };
        let scale = Scale {
            v: &v,
            text: &text,
            per: TICKS,
            bit: 8.0,
        };
        let error = Item::new(Id::new(FRAMING, 0), 0);
        let meets = |i: &Item| i.end.unwrap() >= window.start && i.start < window.end;
        let mut placed: Vec<Placed> = (items.iter().enumerate())
            .filter(|(_, i)| meets(i))
            .map(|(n, i)| {
                let went = match wrong.contains(&n) {
                    true => Went::By(&error),
                    false => Went::Well,
                };
                Placed {
                    wrong: went,
                    ..placed(i, 1, (i.start as f64, i.end.unwrap() as f64), Some(0))
                }
            })
            .collect();
        share(&mut placed);
        let mut stretches = scale.stretches(&uart::schema(), &mut placed);
        let px = |x: &mut f64| *x = (*x - layout.left).round();
        for s in &mut stretches {
            [&mut s.x0, &mut s.x1].into_iter().for_each(px);
            let runs = s.conditions.iter_mut().chain(&mut s.wrong);
            runs.for_each(|(x0, x1)| [x0, x1].into_iter().for_each(px));
            s.said.iter_mut().for_each(|s| px(&mut s.x));
        }
        stretches
    }

    /// A stretch's box, and its words with where they start.
    type Says<'a> = (f64, f64, Option<(f64, &'a str)>);

    fn says(stretches: &[Stretch]) -> Vec<Says<'_>> {
        let each = stretches.iter().map(|s| {
            let said = s.said.as_ref();
            (s.x0, s.x1, said.map(|s| (s.x, s.text.as_str())))
        });
        each.collect()
    }

    fn wide(text: &str) -> f64 {
        f64::from(Text::default().width(Face::Text400, LABEL_PX as f32, text))
    }

    /// Bytes with less room than a "W" needs say their text, whether a "W" is in sight or not, and wider
    /// ones don't.
    #[test]
    fn the_zoom_alone_says_whether_a_row_says_letters_or_lines() {
        let least = wide("W") + 2.0 * PAD;
        let text = format!("{}W", "i".repeat(60));
        for from in [0.0, 600.0] {
            let count = |wide| stretches(&sent(&text, 0.0, wide), from, &[]).len();
            assert_eq!([least - 0.1, least + 0.1].map(count), [1, 0], "from {from}");
        }
    }

    /// The text starts at the window's left edge, with the byte that is cut off there, and not with one
    /// that ends there. A silence of 24 px parts it, and one of 23 doesn't.
    #[test]
    fn a_stretch_is_what_shows_of_a_line_up_to_a_silence() {
        for (from, of) in [(0.0, "abcdef"), (25.0, "cdef"), (30.0, "def")] {
            let shown = stretches(&sent("abcdef", 0.0, 10.0), from, &[]);
            assert_eq!(says(&shown), [(0.0, 60.0 - from, Some((PAD, of)))]);
        }
        let gap = |gap: f64| {
            let items = [sent("hey ", 0.0, 10.0), sent("you", 40.0 + gap, 10.0)].concat();
            stretches(&items, 0.0, &[])
        };
        assert_eq!(says(&gap(23.0)), [(0.0, 93.0, Some((PAD, "hey you")))]);
        let two = [
            (0.0, 40.0, Some((PAD, "hey "))),
            (64.0, 94.0, Some((67.0, "you"))),
        ];
        assert_eq!(says(&gap(24.0)), two);
    }

    /// Words too long for their box stand beside it where the next box leaves them the room, else they
    /// are cut, and a box with no room for a letter and the "…" is empty.
    #[test]
    fn a_stretchs_words_stand_beside_a_box_too_short_for_them_or_are_cut() {
        let long = "MMMMMMMM";
        let room = (wide(long) + 2.0 * PAD).ceil();
        let after = |wide: f64, room: f64| {
            let items = [sent(long, 0.0, wide), sent("a", 8.0 * wide + room, 9.0)].concat();
            let shown = stretches(&items, 0.0, &[]);
            let said = says(&shown)[0].2;
            said.map(|(x, text)| (x, text.to_owned()))
        };
        assert_eq!(after(5.0, room), Some((40.0 + PAD, long.to_owned())));
        assert_eq!(after(5.0, room - 1.0), Some((PAD, "MM…".to_owned())));
        assert_eq!(after(3.0, room - 1.0), None);
    }

    /// Over the box, what is said of one byte is at its place: that something went wrong with it, and
    /// that it has a value it can't know.
    #[test]
    fn what_is_said_of_one_byte_is_at_its_place_in_the_stretch() {
        let mut items = sent("abcdef", 0.0, 10.0);
        for n in [3, 4] {
            items[n].status = Some(Status::Incomplete(Cause(0)));
        }
        let [stretch] = &stretches(&items, 0.0, &[1])[..] else {
            panic!("one stretch");
        };
        assert_eq!(stretch.wrong, [(10.0, 20.0)]);
        assert_eq!(stretch.conditions, [(30.0, 50.0)]);
    }
}
