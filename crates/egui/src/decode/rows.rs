//! The decode's rows among a graph's own, in the order `present::rows` gives: which a graph lays
//! out for it (`Listing`), and drawing them once it has: their names, folded and opened by a
//! chevron, the lines of a tree of decoders that share wires, what each reads, and their items.

use crate::cells::{self, Cell};
use crate::column::{self, ListedRow, Listing, Moment};
use crate::graph::{HeldRow, HeldRows, RowAt, clipped};
use crate::layout::Name;
use crate::palette::Palette;
use crate::rows::ordered;
use crate::track::Places;
use crate::viewer::Facts;
use egui::{
    Id, Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decode::{Item, KindId, Schema};
use escapement_tickwave_present as present;
use escapement_tickwave_present::decoding::{Origin, Running};
use escapement_tickwave_present::rows::{Analysis, Open, Row, Top, depth, tops, without};
use escapement_tickwave_present::wrong::Wrong;
use std::ops::Range;

use super::DecodeState;
use super::menu::{RowMenu, asked_at, opens};
use super::opened::Opened;
use super::reading::{self, Reading};

/// How tall the row that stands for a decoder is, and another of its rows; where a row has items
/// over one another, how far apart its lanes are, and the room about them.
const DECODER: f32 = 34.0;
const OTHER: f32 = 24.0;
const PITCH: f32 = 20.0;
const ABOUT: f32 = 6.0;
/// How tall a lane is: its boxes, and the room about them.
const LANE: f32 = 24.0;
/// How far a wire's name is set in under its decoder's, and a decoder's by each it is stacked on.
const UNDER: f32 = 20.0;
const STEP: f32 = 9.0;
/// The left of a tree's lines, how far they reach toward a name, and how far under a name's middle
/// they start, clear of its grip or its letters.
const TREE: f32 = 9.0;
const REACH: f32 = 6.0;
const CLEAR: f32 = 9.0;
/// The least of a name that a decoder's reading leaves it.
const NAME_LEAST: f32 = 48.0;

/// The rows of a graph whose decoders have theirs among its channels.
#[derive(Clone, Debug, Default)]
pub(super) struct Listed {
    pub(super) listing: Listing,
    /// What each row of the listing is: a channel by its place in the recording, an analysis by its
    /// lane.
    pub(super) rows: Vec<Row>,
    /// The decode's run it was read from, whose lanes `rows` number.
    pub(super) run: u64,
    /// Every decoder is open, which none can be shut from.
    pub(super) all: bool,
}

/// The lanes of `schema` that its row `row` takes.
fn lanes_of(schema: &Schema, row: usize) -> Range<usize> {
    let (_, taken) = schema.layout();
    let mut lanes = schema.kinds.iter().zip(taken).filter(|(k, _)| k.row == row);
    lanes.next().map_or(0..0, |(_, lanes)| lanes)
}

/// Where the lanes of `schema`'s row `row` lie in `rect`, the row it is drawn in: about its
/// middle, closer together where it is too low for them.
fn lanes_in(schema: &Schema, row: usize, rect: Rect) -> impl Iterator<Item = (usize, Rect)> {
    let lanes = lanes_of(schema, row);
    let tall = lanes.len().saturating_sub(1) as f32 * PITCH + LANE;
    let by = (rect.height() / tall).min(1.0);
    let top = rect.center().y - by * tall / 2.0;
    lanes.enumerate().map(move |(n, lane)| {
        let y = top + by * n as f32 * PITCH;
        let y = y..=y + by * LANE;
        (lane, Rect::from_x_y_ranges(rect.x_range(), y))
    })
}

/// A track's places where all it shows is row `row` of `schema`, in `rect`.
pub(crate) fn row_in(schema: &Schema, row: usize, rect: Rect) -> Places {
    let mut places = Places {
        shown: vec![rect],
        lanes: vec![Rect::NOTHING; schema.layout().0],
        parts: vec![Rect::NOTHING; schema.bits_rows().len()],
    };
    for (lane, at) in lanes_in(schema, row, rect) {
        places.lanes[lane] = at;
    }
    places
}

/// `row_in` of the schema's first row: with a lane under another only where some of what it shows
/// `overlap`.
pub(crate) fn lead_in(schema: &Schema, rect: Rect, overlap: bool) -> Places {
    let mut places = row_in(schema, schema.lead, rect);
    if !overlap {
        let lanes = lanes_of(schema, schema.lead);
        if let Some((first, others)) = places.lanes[lanes].split_first_mut() {
            let spare = ((rect.height() - LANE) / 2.0).max(0.0);
            *first = rect.shrink2(vec2(0.0, spare));
            others.fill(Rect::NOTHING);
        }
    }
    places
}

/// How tall row `row` of `schema` is where it stands for its decoder.
pub(crate) fn decoder_tall(schema: &Schema, row: usize) -> f32 {
    tall(schema, row, DECODER)
}

/// How tall row `row` of `schema` is: `one` where its items never lie over one another.
fn tall(schema: &Schema, row: usize, one: f32) -> f32 {
    match lanes_of(schema, row).len() {
        0 | 1 => one,
        n => n as f32 * PITCH + ABOUT,
    }
}

/// The decode whose rows they are, and the graph's channels with the names it shows them under.
#[derive(Clone, Copy)]
pub(super) struct Of<'a> {
    pub(super) r: &'a Running,
    pub(super) recipe: &'a Recipe,
    pub(super) facts: &'a Facts,
    pub(super) names: &'a [(usize, &'a str)],
}

impl Of<'_> {
    /// The channels analysis `k` reads itself, in its ports' order.
    pub(super) fn wires(&self, k: usize) -> Vec<usize> {
        let (host, id) = (&self.r.host, self.r.lanes[k].id);
        let place = |name: &str| self.facts.channels.iter().position(|c| c.name == name);
        present::rows::wires(self.recipe, host.name(id), host.definition(id), place)
    }

    pub(super) fn name(&self, channel: usize) -> Name<'_> {
        Name::of(self.names, self.facts, channel)
    }

    /// The analyses of `stack` as `present::rows` takes them, their wires by the channels' places
    /// in the recording.
    fn analyses(&self, stack: &[usize]) -> Vec<Analysis> {
        (stack.iter())
            .map(|&k| {
                let lane = &self.r.lanes[k];
                let over = lane.reads.and_then(|u| stack.iter().position(|&j| j == u));
                let wires = lane.reads.map_or_else(|| self.wires(k), |_| vec![]);
                Analysis::of(&lane.schema, over, wires)
            })
            .collect()
    }
}

/// What a graph shows, as it lists its rows by: its traces, its lanes and the host's order of
/// channels.
pub(super) struct Shows<'a> {
    pub(super) traces: Vec<usize>,
    pub(super) lanes: &'a [usize],
    pub(super) order: &'a [usize],
}

impl Shows<'_> {
    fn has(&self, channel: usize) -> bool {
        self.traces.contains(&channel) || self.lanes.contains(&channel)
    }

    /// The channels that have a row, or would but for the host hiding them, one of `analyses`'
    /// wires: in the host's order, then the others.
    fn channels(&self, analyses: &[Analysis]) -> Vec<usize> {
        let bound = || analyses.iter().flat_map(|a| a.wires.iter().copied());
        let first = self.order.iter().copied();
        let mut channels: Vec<usize> = vec![];
        for c in first.chain(plain(self)).chain(bound()) {
            if !channels.contains(&c) && (self.has(c) || bound().any(|w| w == c)) {
                channels.push(c);
            }
        }
        channels
    }
}

/// The rows of a decode among a graph's, none of a decoder in `hidden`, and every one of those in `open`,
/// or of all of them with None; in an article laid out as `reading` has them.
pub(super) fn listed(
    of: &Of<'_>,
    shows: &Shows<'_>,
    reading: &Reading,
    (hidden, open): (&[String], Option<&[String]>),
) -> Listed {
    let r = of.r;
    // One taken out goes at once, while the rest wait to be bound without it.
    let stays = |&k: &usize| {
        let id = r.host.name(r.lanes[k].id);
        of.recipe.analyses.iter().any(|a| a.id == id)
    };
    let stack: Vec<usize> = r.stack_order().into_iter().filter(stays).collect();
    let id = |a: usize| r.host.name(r.lanes[stack[a]].id);
    let within = |ids: &[String]| -> Vec<usize> {
        let has = |&a: &usize| ids.iter().any(|of| of == id(a));
        (0..stack.len()).filter(has).collect()
    };
    let mut analyses = without(&of.analyses(&stack), &within(hidden));
    let channels = shows.channels(&analyses);
    for w in analyses.iter_mut().flat_map(|a| &mut a.wires) {
        *w = channels.iter().position(|c| c == w).unwrap_or_default();
    }
    let cited = (reading.cited.as_ref())
        .and_then(|c| Some(((0..stack.len()).find(|&a| id(a) == c.id)?, c)));
    let open = Open {
        analyses: open.map_or_else(|| (0..stack.len()).collect(), within),
        hidden: (0..channels.len())
            .filter(|&c| !shows.has(channels[c]))
            .collect(),
        wires: reading.on,
        cited: cited.filter(|(_, c)| !c.all).map(|(a, c)| (a, c.row)),
    };
    let mut out = Listed::default();
    for (block, top) in tops(channels.len(), &analyses).iter().enumerate() {
        let (name, moved) = match top {
            Top::Channel(c) => {
                let name = of.name(channels[*c]).whole;
                (name.to_owned(), vec![channels[*c]])
            }
            Top::Group(all) => {
                let roots = all.iter().filter(|&&a| analyses[a].over.is_none());
                let names: Vec<&str> = roots.map(|&a| r.lanes[stack[a]].name.as_str()).collect();
                let wires = all.iter().flat_map(|&a| &analyses[a].wires);
                (names.join(", "), wires.map(|&w| channels[w]).collect())
            }
        };
        // One that is alone on its wires has them under it.
        let tree = matches!(top, Top::Group(all) if all.len() > 1 || analyses[all[0]].shares);
        let rows = (top.rows(&analyses, &open).into_iter())
            .chain(reading::fewer(top, cited))
            .map(|row| placed(&analyses, &stack, &channels, tree, row));
        for (is, inset) in rows {
            let row = match is {
                Row::Channel(c) | Row::Wire(c) => ListedRow::Channel(c),
                _ => held(r, &is),
            };
            out.listing.rows.push(column::Listed { row, block, inset });
            out.rows.push(is);
        }
        let folded = |c: &usize| shows.has(*c) && out.listing.channel(*c).is_none();
        let folded: Vec<usize> = moved.iter().copied().filter(|c| folded(c)).collect();
        out.listing.folded.extend(folded);
        out.listing.blocks.push((name, moved));
    }
    out
}

/// `row`, with the recording's channel or the lane of the decode it is of, and how far its name is
/// set in, in a `tree` or not.
fn placed(
    analyses: &[Analysis],
    stack: &[usize],
    channels: &[usize],
    tree: bool,
    row: Row,
) -> (Row, f32) {
    match row {
        Row::Channel(c) => (Row::Channel(channels[c]), 0.0),
        Row::Wire(c) => (Row::Wire(channels[c]), if tree { 0.0 } else { UNDER }),
        Row::Decoder {
            analysis,
            row,
            depth,
        } => {
            let analysis = stack[analysis];
            let row = Row::Decoder {
                analysis,
                row,
                depth,
            };
            (row, depth as f32 * STEP)
        }
        Row::Track { analysis, row } => {
            let inset = depth(analyses, analysis) as f32 * STEP;
            let analysis = stack[analysis];
            (Row::Track { analysis, row }, inset)
        }
        Row::Bits { analysis, bits } => {
            let analysis = stack[analysis];
            (Row::Bits { analysis, bits }, 0.0)
        }
        Row::More { analyses, wires } => {
            let analyses = analyses.into_iter().map(|a| stack[a]).collect();
            let wires = wires.into_iter().map(|w| channels[w]).collect();
            (Row::More { analyses, wires }, 0.0)
        }
    }
}

/// The channels of `shows` as a graph alone orders them.
fn plain<'a>(shows: &'a Shows<'_>) -> impl Iterator<Item = usize> + 'a {
    use crate::rows::Row as Own;
    (ordered(&shows.traces, shows.lanes, shows.order).into_iter()).filter_map(|r| match r {
        Own::Trace(i) => Some(shows.traces[i]),
        Own::Lane(k) => Some(shows.lanes[k]),
        Own::Held(_) | Own::Under(_) | Own::Made(_) => None,
    })
}

/// `row`, one of a decoder's, as a graph holds room for it.
fn held(r: &Running, row: &Row) -> ListedRow {
    let (analysis, part, height) = match *row {
        Row::Decoder { analysis, row, .. } => {
            let height = decoder_tall(&r.lanes[analysis].schema, row);
            (analysis, (0, 0), height)
        }
        Row::Track { analysis, row } => {
            let height = tall(&r.lanes[analysis].schema, row, OTHER);
            (analysis, (1, row), height)
        }
        Row::Bits { analysis, bits } => (analysis, (2, bits), OTHER),
        Row::More { .. } => (0, (4, 0), OTHER),
        Row::Channel(_) | Row::Wire(_) => (0, (3, 0), 0.0),
    };
    let key = Id::unique(("decoded row", r.host.name(r.lanes[analysis].id), part));
    ListedRow::Held { height, key }
}

fn row_at((_, row): (&Row, &HeldRow)) -> RowAt {
    RowAt {
        at: row.rect.y_range(),
        kept: row.kept,
    }
}

/// The rows of a listing where the graph laid them, as a decode draws in them.
pub(super) struct Laid<'a> {
    pub(super) listed: &'a Listed,
    pub(super) held: &'a HeldRows,
    /// The plot, as far as the rows show.
    pub(super) plot: Rect,
}

impl Laid<'_> {
    /// Each row of analysis `k`, and where it lies.
    fn of(&self, k: usize) -> impl Iterator<Item = (&Row, &HeldRow)> {
        (self.listed.rows.iter().zip(&self.held.rows))
            .filter(move |(row, _)| analysis(row) == Some(k))
    }

    /// `row` across the plot.
    fn across(&self, row: &HeldRow) -> Rect {
        Rect::from_x_y_ranges(self.plot.x_range(), row.rect.y_range())
    }

    /// The part the rows of analysis `k` show in, by its place among the graph's.
    pub(super) fn part(&self, k: usize) -> usize {
        self.of(k).next().map_or(0, |(_, at)| self.part_of(at))
    }

    /// The part `row` shows in: the last where that is of those kept.
    fn part_of(&self, row: &HeldRow) -> usize {
        usize::from(row.kept && self.held.parts.len() > 1)
    }

    /// The decoders' rows out of sight that Tab goes on to.
    fn beyond_sight(&self) -> Vec<usize> {
        let rows = self.listed.rows.iter().zip(&self.held.rows).enumerate();
        let decoders = rows.filter(|(_, (row, _))| matches!(row, Row::Decoder { .. }));
        cells::beyond_sight(decoders.map(|(i, (_, at))| (i, at.rect.intersects(self.clip(at)))))
    }

    /// What shows of the rows that `row` is one of.
    fn clip(&self, row: &HeldRow) -> Rect {
        self.held.parts[self.part_of(row)].clip
    }

    /// Whether what the reader moves as `block` has rows for its wires.
    fn wired(&self, block: usize) -> bool {
        (self.listed.rows.iter().zip(&self.listed.listing.rows))
            .any(|(row, listed)| listed.block == block && matches!(row, Row::Wire(_)))
    }

    /// Where the rows and lanes of analysis `k`, of `schema`, lie across the plot.
    pub(super) fn places(&self, schema: &Schema, k: usize) -> Places {
        let mut places = Places {
            shown: vec![],
            lanes: vec![Rect::NOTHING; schema.layout().0],
            parts: vec![Rect::NOTHING; schema.bits_rows().len()],
        };
        for (row, at) in self.of(k) {
            let rect = self.across(at);
            places.shown.push(rect);
            match *row {
                Row::Decoder { row, .. } | Row::Track { row, .. } => {
                    for (lane, at) in lanes_in(schema, row, rect) {
                        places.lanes[lane] = at;
                    }
                }
                Row::Bits { bits, .. } => places.parts[bits] = rect,
                _ => {}
            }
        }
        places
    }

    /// Where the row of analysis `k`, of `schema`, lies that draws items of `kind`: the first one it
    /// has where that is shut away.
    pub(super) fn row_of(&self, schema: &Schema, k: usize, kind: KindId) -> Option<RowAt> {
        let own = schema.kind(kind)?.row;
        let draws =
            |r: &Row| matches!(r, Row::Decoder { row, .. } | Row::Track { row, .. } if *row == own);
        let mut rows = self.of(k).filter(|(row, _)| draws(row));
        rows.next().map(row_at).or_else(|| self.first_of(k))
    }

    /// Where the first row of analysis `k` lies.
    pub(super) fn first_of(&self, k: usize) -> Option<RowAt> {
        self.of(k).next().map(row_at)
    }

    /// What the reader does on the plot over the rows of analysis `id`, its lane `k`.
    pub(super) fn respond(&self, ui: &mut Ui, k: usize, id: &str) -> Option<Response> {
        let base = ui.make_persistent_id(("tickwave decoded rows", id));
        clipped(ui, self.held.parts[self.part(k)].clip, |ui| {
            // Clicks, not the focus: the plot is the Tab stop, and its drags pass through.
            (self.of(k).enumerate())
                .map(|(n, (_, at))| ui.interact(self.across(at), base.with(n), Sense::CLICK))
                .reduce(|a, b| a.union(b))
        })
    }

    /// Puts `shapes`, those of each part's rows, where the graph kept a place for what they draw: under
    /// its cursors.
    pub(super) fn paint(&self, ui: &Ui, shapes: Vec<Vec<Shape>>) {
        for (part, shapes) in self.held.parts.iter().zip(shapes) {
            let painter = ui.painter().with_clip_rect(self.plot.intersect(part.clip));
            painter.set(part.plots, Shape::Vec(shapes));
        }
    }
}

fn analysis(row: &Row) -> Option<usize> {
    match *row {
        Row::Decoder { analysis, .. }
        | Row::Track { analysis, .. }
        | Row::Bits { analysis, .. } => Some(analysis),
        Row::Channel(_) | Row::Wire(_) | Row::More { .. } => None,
    }
}

/// The item of `lane` its row `row` has at `tick` of the axis, in as many of its words as `room`
/// points hold: those of the error that happened to it by `wrong` before its own.
fn said(
    painter: &Painter,
    p: &Palette,
    (r, k, row): (&Running, usize, usize),
    wrong: &Wrong,
    window: &Range<i64>,
    tick: i64,
    room: f32,
) -> Option<String> {
    let lane = &r.lanes[k];
    let src = r.source(k, window);
    if !window.contains(&tick) {
        return None;
    }
    let lead = row == lane.schema.lead;
    let on = |i: &&Item| lane.schema.kind(i.id.kind).is_some_and(|k| k.row == row);
    let apart = |i: &&Item| lead && wrong.apart.binary_search(&i.id).is_ok();
    let at = tick..tick.saturating_add(1);
    let meeting = || (src.density).meeting(src.items, &lane.map, &at, src.settled);
    let item = meeting().find(apart).or_else(|| meeting().find(on))?;
    let error = (wrong.items.get(&item.id).filter(|_| lead)).and_then(|e| src.items.get(e));
    let texts = (error.into_iter().chain([item]))
        .flat_map(|i| present::candidates(&lane.schema, &lane.labels, src.items, i));
    let wide = |s: &String| crate::draw::text_width(painter, p, s, &p.figures);
    let mut texts = texts.peekable();
    let fullest = texts.peek().cloned()?;
    // Where none fits whole, the fullest one's start.
    present::first_fitting(texts, room, |s| s, wide).or_else(|| {
        let (cut, _) = cells::cut(painter, &fullest, &p.figures, p.ink, room);
        Some(cut.rows.iter().map(|row| row.text()).collect())
    })
}

/// How the decoders' names are drawn: whether each opens its settings, and whether chevrons open
/// and shut their rows, as they don't while every one is open for the graph's shaping.
#[derive(Clone, Copy)]
pub(super) struct Naming {
    pub(super) named: bool,
    pub(super) folds: bool,
    /// Whether the graph draws its grips' dots, and a chevron with them.
    pub(super) grips: bool,
}

/// The names of the decode's rows in the graph's column, with their chevrons, what each reads, and
/// the lines of the trees. A chevron opens its decoder's rows and shuts them; a name opens its
/// settings, and asks for its rows' menu, as a right click does that is in the column off the names.
pub(super) fn names(
    ui: &mut Ui,
    p: &Palette,
    of: &Of<'_>,
    laid: &Laid<'_>,
    (window, beside_it): (&Range<i64>, Option<Pos2>),
    naming: Naming,
    state: &mut DecodeState,
) {
    let r = of.r;
    let set_up = state.set_up.take();
    tree(ui, p, laid);
    let rows = laid.listed.rows.iter().zip(&laid.held.rows);
    let beyond = laid.beyond_sight();
    for (i, ((row, at), listed)) in rows.zip(&laid.listed.listing.rows).enumerate() {
        let (cell, clip) = (at.rect.with_max_x(laid.held.plot), laid.clip(at));
        let Some(k) = analysis(row) else {
            clipped(ui, clip, |ui| reading::more(ui, p, of, (row, cell), state));
            continue;
        };
        if !cell.intersects(clip) && !beyond.contains(&i) {
            continue;
        }
        let painter = ui.painter().with_clip_rect(clip);
        let (lane, id) = (&r.lanes[k], r.host.name(r.lanes[k].id));
        if let Some(at) = beside_it.filter(|&at| cell.intersect(clip).contains(at)) {
            state.row_menu = Some(RowMenu { at, id: id.into() });
        }
        let decoder = matches!(row, Row::Decoder { .. });
        let quiet = match *row {
            Row::Decoder { row, .. } => {
                let is_open = !naming.folds || state.opens(id);
                beside(of, k, is_open.then_some(row), laid.wired(listed.block))
            }
            _ => String::new(),
        };
        let (name, reads) = match *row {
            Row::Decoder { row, .. } => (lane.name.as_str(), Some(row)),
            Row::Track { row, .. } => (
                lane.schema.rows.get(row).map_or("", |n| n.as_ref()),
                Some(row),
            ),
            Row::Bits { bits, .. } => (lane.schema.bits_rows().nth(bits).unwrap_or_default(), None),
            _ => continue,
        };
        let mut drawn = Cell {
            rect: cell,
            y: cell.center().y,
            inset: listed.inset,
            folds: true,
            right: cells::reads_to(cell.x_range()),
            name,
            ink: if decoder { p.ink } else { p.ink_2 },
            quiet: &quiet,
            reading: &[],
        };
        let wide = crate::draw::text_width(&painter, p, name, &p.labels);
        let room = drawn.right - drawn.left() - wide.min(NAME_LEAST) - 8.0;
        let reading = (reads.zip(laid.held.at)).and_then(|(row, at)| {
            let wrong = state.wrong.of(r, k, r.source(k, window).store);
            said(&painter, p, (r, k, row), wrong, window, at, room)
        });
        drawn.reading = reading.as_slice();
        let (at, was_cut) = drawn.paint(&painter, p);
        if decoder {
            clipped(ui, clip, |ui| {
                if naming.folds && opens(r, k) && !state.reading.cites(id) {
                    let who = (id, name);
                    fold(ui, p, cell, listed.inset, who, naming, &mut state.opened);
                }
                if naming.named {
                    let of = (id, name, settings_says(r, k));
                    settings(ui, p, at, of, naming, (set_up.as_deref(), state));
                } else if was_cut {
                    cells::whole_name(ui, at, ("tickwave decoder", id), name);
                }
            });
        }
    }
}

/// What stands after the name of decoder `k`: the name of its row there, `opened`, among its others;
/// else the decoder it reads, or its wires, unless they are `wired`, with rows of their own.
fn beside(of: &Of<'_>, k: usize, opened: Option<usize>, wired: bool) -> String {
    let lane = &of.r.lanes[k];
    match (opened, lane.reads) {
        (Some(row), _) => {
            (lane.schema.rows.get(row)).map_or(String::new(), |name| name.to_string())
        }
        (None, Some(u)) => format!("on {}", of.r.lanes[u].name),
        (None, None) if wired => String::new(),
        (None, None) => {
            let wires = of.wires(k);
            let names: Vec<&str> = wires.iter().map(|&c| of.name(c).shown).collect();
            names.join(" ")
        }
    }
}

/// The chevron of the decoder named `name`, its analysis `id`, in `cell`.
fn fold(
    ui: &mut Ui,
    p: &Palette,
    cell: Rect,
    inset: f32,
    (id, name): (&str, &str),
    naming: Naming,
    opened: &mut Opened,
) {
    let rect = column::chevron_rect(cell).translate(vec2(inset, 0.0));
    let is_open = opened.has(id);
    let base = ui.make_persistent_id(("tickwave decoder's rows", id));
    let response = ui.interact(rect, base, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}'s rows")));
    (ui.ctx()).accesskit_node_builder(response.id, |node| node.set_expanded(is_open));
    if response.clicked() {
        opened.turn(id, !is_open);
        // Laid out again this frame, the rows there as the press is let go of.
        ui.ctx()
            .request_discard("a decoder's rows were opened or shut");
    }
    if !naming.grips {
        return;
    }
    if response.hovered() {
        ui.painter().rect_filled(rect, 4.0, p.wash);
    }
    cells::ring(ui, p, &response);
    cells::chevron(ui.painter(), rect.center(), is_open, p.ink);
}

/// What the name of decoder `k` says on hover: what it opens, and where the decode record doesn't
/// give the decoder whole, what it gives of it and how far its pass is.
fn settings_says(r: &Running, k: usize) -> String {
    let mut says = format!("{}: its ports and settings", r.lanes[k].name);
    if r.origin(k) != Origin::Record {
        says += &format!("\n{}\n{}", r.recorded_plainly(k), r.pass_says(k));
    }
    says
}

/// The name of the decoder `name`, its analysis `id`, over the text at `at`: a button for its
/// settings, which `says` so on hover, and which open where they were `set_up` too.
fn settings(
    ui: &mut Ui,
    p: &Palette,
    at: Rect,
    (id, name, says): (&str, &str, String),
    naming: Naming,
    (set_up, state): (Option<&str>, &mut DecodeState),
) {
    let base = ui.make_persistent_id(("tickwave track name", id));
    let is_open = state.decoders.is_on(id);
    let n = cells::name_button(ui, p, (at, base), (name, &says), is_open, naming.grips);
    if let Some(at) = asked_at(ui, &n) {
        let id = id.to_owned();
        state.row_menu = Some(RowMenu { at, id });
    } else if n.clicked() || set_up == Some(id) {
        state.edit_decoder(id, &n);
    }
}

/// The lines at the names of decoders under the wires they share, with one that is hidden too: down
/// from the first wire to the last decoder that reads them, a tick to each, and from each decoder to
/// those stacked on it.
fn tree(ui: &Ui, p: &Palette, laid: &Laid<'_>) {
    let stroke = Stroke::new(1.0, p.rule);
    let rows: Vec<(&Row, Rect, usize)> = (laid.listed.rows.iter().zip(&laid.held.rows))
        .zip(&laid.listed.listing.rows)
        .map(|((row, at), l)| (row, at.rect, l.block))
        .collect();
    for block in 0..laid.listed.listing.blocks.len() {
        let of = || rows.iter().filter(move |(_, _, b)| *b == block);
        let leads = of().filter(|(row, ..)| matches!(row, Row::Decoder { .. }));
        let under = matches!(of().next(), Some((Row::Wire(_), ..)));
        if leads.count() < 2 && !under {
            continue;
        }
        let clip = (laid.held.rows.iter().zip(&laid.listed.listing.rows))
            .find(|(_, l)| l.block == block)
            .map_or(Rect::NOTHING, |(at, _)| laid.clip(at));
        let painter = ui.painter().with_clip_rect(clip);
        let line = |a, b| _ = painter.line_segment([a, b], stroke);
        let base = laid.held.rows[0].rect.left() + TREE;
        let on_wires = |row: &Row| match *row {
            Row::Wire(_) => true,
            Row::Decoder { depth, .. } => depth == 0,
            _ => false,
        };
        let ends: Vec<f32> = of()
            .filter(|(row, ..)| on_wires(row))
            .map(|(_, rect, _)| rect.center().y)
            .collect();
        if let (Some(&first), Some(&last)) = (ends.first(), ends.last()) {
            // The first row's grip is where its tick would be.
            line(pos2(base, first + CLEAR + 2.0), pos2(base, last));
            for &y in &ends[1..] {
                line(pos2(base, y), pos2(base + REACH, y));
            }
        }
        // The middle of the last decoder at each depth: one under it is stacked on that.
        let mut middles: Vec<f32> = vec![];
        for (row, rect, _) in of() {
            let Row::Decoder { depth, .. } = **row else {
                continue;
            };
            let y = rect.center().y;
            middles.truncate(depth);
            if let Some(up) = middles.last() {
                let x = base + 3.0 + depth as f32 * STEP;
                line(pos2(x, up + CLEAR), pos2(x, y));
                line(pos2(x, y), pos2(x + REACH, y));
            }
            middles.push(y);
        }
    }
}

/// When what the names read is for, of the item selected: `item` of lane `k`.
pub(super) fn moment(
    r: &Running,
    k: usize,
    item: &Item,
    timebase: escapement_tickwave_view::format::model::Ratio,
) -> Moment {
    let map = &r.lanes[k].map;
    let words = present::when(map, timebase, item.start, item.recorded_end());
    let (time, long) = match words.split_once(" for ") {
        Some((time, long)) => (time.to_owned(), Some(long.to_owned())),
        None => (words, None),
    };
    Moment {
        tick: map.axis_saturating(item.start),
        span: Some(super::on_axis(map, item.start, item.end)),
        time,
        long,
        marked: present::condition(item),
    }
}
