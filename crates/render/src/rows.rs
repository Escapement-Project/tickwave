//! A figure's rows from top to bottom, as a view lists them (web/src/elements/listing.ts): its
//! channels in the ask's order, each decoder among them at the place of its first wire, a row with
//! what it stands on beside its name, and those that share wires as one tree under them. A view folds
//! a decoder's other rows away until its reader opens it, and a figure until the ask does.

use escapement_tickwave_decode::Id;
use escapement_tickwave_present::rows::{Analysis, Open, Row, Top, depth, tops, without};
use escapement_tickwave_view::ChannelInfo;

use crate::decoded::{Decode, Places};
use crate::scene::{Item, Paint};
use crate::text::{Face, Text, elide, elide_name};
use crate::{Planned, Unfold, plot};

/// The size of a row's name, and of what stands beside it, in CSS px.
pub(crate) const NAME_PX: f64 = 13.0;
const BESIDE_PX: f64 = 11.5;
/// Where a name starts from the figure's left: one alone, and one in a tree, `STEP` further for each
/// decoder it stands on. And where the tree's lines run, and how far they reach toward a name.
const NAME_LEFT: f64 = 6.0;
const IN_TREE: f64 = 22.0;
const STEP: f64 = 9.0;
const TREE: f64 = 8.0;
const REACH: f64 = 6.0;
/// How far under a name's middle the line to what stands on it starts.
const CLEAR: f64 = 9.0;
/// Between a name and what stands beside it, and between that and the plot.
pub(crate) const GAP: f64 = 8.0;

/// What a row draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Is {
    /// The channel, or the overlaid channels, planned at this place.
    Planned(usize),
    /// The lengths of the pulses of the channel planned at this place.
    Lengths(usize),
    /// The items of row `row` of an analysis's schema.
    Items { analysis: usize, row: usize },
    /// The parts and bits of an analysis's items, in its bits row `bits`.
    Bits { analysis: usize, bits: usize },
}

impl Is {
    /// The place among those planned of what it draws, where that is a channel's.
    pub fn planned(self) -> Option<usize> {
        match self {
            Is::Planned(p) | Is::Lengths(p) => Some(p),
            Is::Items { .. } | Is::Bits { .. } => None,
        }
    }
}

/// A row, and what the names column says of it.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub is: Is,
    pub name: String,
    pub beside: String,
    /// Whether it stands for its decoder, whose items' errors it says.
    pub lead: bool,
    /// How many decoders it stands on in its tree; None outside one.
    depth: Option<usize>,
    /// Whether a line of the tree leads to it: a wire's, or a decoder's.
    branch: bool,
    /// Which of the things that a view's reader moves whole it belongs to.
    of: usize,
}

impl Line {
    /// Where its name starts.
    pub fn left(&self) -> f64 {
        self.depth
            .map_or(NAME_LEFT, |depth| IN_TREE + depth as f64 * STEP)
    }

    /// Whether a view folds it away under its decoder.
    fn inner(&self) -> bool {
        match self.is {
            Is::Planned(_) => self.branch,
            Is::Items { .. } => !self.branch,
            Is::Bits { .. } | Is::Lengths(_) => true,
        }
    }

    /// The width of the names column that shows its name and what stands beside it whole.
    pub fn gutter(&self, text: &Text) -> f64 {
        let width = |face, px: f64, t: &str| f64::from(text.width(face, px as f32, t));
        let beside = match self.beside.is_empty() {
            true => 0.0,
            false => GAP + width(Face::Text400, BESIDE_PX, &self.beside),
        };
        self.left() + width(Face::Text600, NAME_PX, &self.name) + beside + GAP
    }
}

/// The rows of `planned`, and of `decode`'s analyses with those the `folds` say open, their wires
/// among them whatever is folded where these say so; or of the group
/// of the item `cited` its own row, wires and bits alone.
pub(crate) fn list(
    planned: &[Planned],
    infos: &[ChannelInfo],
    decode: Option<&Decode>,
    folds: (&Unfold, bool),
    cited: Option<(usize, Id)>,
) -> Vec<Line> {
    let mut of = Of::new(planned, infos, decode);
    let open = of.open(folds, cited);
    let cited = open.cited.map(|(a, _)| a);
    of.analyses = without(&of.analyses, &of.hidden(cited));
    let mut lines = vec![];
    for (block, top) in tops(of.channels.len(), &of.analyses).iter().enumerate() {
        // What a cited item's group has besides, a view offers to open; a figure can't.
        let mut rows = top.rows(&of.analyses, &open);
        rows.retain(|row| !matches!(row, Row::More { .. }));
        let cites = |all: &Vec<usize>| open.cited.is_some_and(|(a, _)| all.contains(&a));
        let among = Among {
            of: block,
            tree: rows.len() > 1 && matches!(top, Top::Group(_)),
            wired: rows.iter().any(|row| matches!(row, Row::Wire(_))),
            flat: matches!(top, Top::Group(all) if cites(all)),
        };
        lines.extend(rows.iter().flat_map(|row| of.lines(row, &among)));
    }
    lines
}

type Lanes = [escapement_tickwave_present::decoding::Lane];

/// What the rows are of.
struct Of<'a> {
    planned: &'a [Planned],
    infos: &'a [ChannelInfo],
    decode: Option<&'a Decode>,
    lanes: &'a Lanes,
    /// The first channel of each of `planned`, then the wires that have no row: those still hold
    /// their decoder's place.
    channels: Vec<usize>,
    /// The decode's lanes, each after the one it reads, and as `present::rows` takes them.
    stack: Vec<usize>,
    analyses: Vec<Analysis>,
}

impl<'a> Of<'a> {
    fn new(planned: &'a [Planned], infos: &'a [ChannelInfo], decode: Option<&'a Decode>) -> Self {
        let lanes = decode.map_or(&[][..], |d| &d.running.lanes[..]);
        let stack = decode.map_or_else(Vec::new, |d| d.running.stack_order());
        let mut channels: Vec<usize> = planned.iter().map(Planned::first).collect();
        let mut place = |channel: usize| {
            channels
                .iter()
                .position(|&c| c == channel)
                .unwrap_or_else(|| {
                    channels.push(channel);
                    channels.len() - 1
                })
        };
        let analyses = (stack.iter())
            .map(|&k| {
                let over = (lanes[k].reads).and_then(|u| stack.iter().position(|&j| j == u));
                let wires = decode.map_or_else(Vec::new, |d| d.wires(k));
                Analysis::of(
                    &lanes[k].schema,
                    over,
                    wires.into_iter().map(&mut place).collect(),
                )
            })
            .collect();
        Self {
            planned,
            infos,
            decode,
            lanes,
            channels,
            stack,
            analyses,
        }
    }

    /// The analyses without a row, by their places: all that are hidden, but the one `cited`.
    fn hidden(&self, cited: Option<usize>) -> Vec<usize> {
        let Some(d) = self.decode else { return vec![] };
        let name = |a: usize| d.running.host.name(self.lanes[self.stack[a]].id);
        let all = (0..self.stack.len()).filter(|&a| cited != Some(a));
        all.filter(|&a| d.hidden.iter().any(|id| id == name(a)))
            .collect()
    }

    fn open(&self, (unfold, wires): (&Unfold, bool), cited: Option<(usize, Id)>) -> Open {
        let name = |k: usize| self.decode.map(|d| d.running.host.name(self.lanes[k].id));
        let opened = |a: &usize| name(self.stack[*a]).is_some_and(|id| unfold.has(id));
        Open {
            analyses: (0..self.stack.len()).filter(opened).collect(),
            hidden: (self.planned.len()..self.channels.len()).collect(),
            wires,
            cited: cited.and_then(|(k, id)| {
                let row = self.lanes[k].schema.kind(id.kind)?.row;
                Some((self.stack.iter().position(|&j| j == k)?, row))
            }),
        }
    }

    /// `row` as the figure has it: a channel's with that of its pulses' lengths, where it has one.
    fn lines(&self, row: &Row, among: &Among) -> Vec<Line> {
        match *row {
            Row::Channel(p) | Row::Wire(p) => {
                let planned = &self.planned[p];
                let line = Line {
                    is: Is::Planned(p),
                    name: planned.name(self.infos),
                    beside: String::new(),
                    lead: false,
                    depth: among.tree.then_some(0),
                    branch: matches!(row, Row::Wire(_)),
                    of: among.of,
                };
                let lengths = planned.has_lengths().then(|| Line {
                    is: Is::Lengths(p),
                    name: crate::lengths::NAME.to_owned(),
                    branch: false,
                    ..line.clone()
                });
                std::iter::once(line).chain(lengths).collect()
            }
            Row::Decoder { analysis, row, .. } => {
                let wires = || {
                    let named = |&w: &usize| self.infos.get(self.channels[w]);
                    let named = self.analyses[analysis].wires.iter().filter_map(named);
                    named.map(|i| i.name.as_str()).collect::<Vec<_>>().join(" ")
                };
                vec![among.decoder(self, analysis, row, wires)]
            }
            Row::Track { analysis, row } => {
                vec![among.track(self, analysis, row)]
            }
            Row::Bits { analysis, bits } => {
                vec![among.bits(self, analysis, bits)]
            }
            Row::More { .. } => vec![],
        }
    }
}

/// What a decoder's rows stand among.
struct Among {
    of: usize,
    tree: bool,
    /// Whether a wire of theirs has a row.
    wired: bool,
    /// Whether what they stand on is left out, as around a cited item.
    flat: bool,
}

impl Among {
    fn line(&self, all: &Of, a: usize, is: Is, name: &str) -> Line {
        let stands_on = || depth(&all.analyses, a);
        Line {
            is,
            name: name.to_owned(),
            beside: String::new(),
            lead: false,
            depth: (self.tree).then(|| if self.flat { 0 } else { stands_on() }),
            branch: false,
            of: self.of,
        }
    }

    /// The row `row` that is beside analysis `a`'s name, and after it the one it reads, or its `wires`
    /// where they have no rows; or the row's own name where that isn't the one that stands for it.
    fn decoder(&self, all: &Of, a: usize, row: usize, wires: impl FnOnce() -> String) -> Line {
        let k = all.stack[a];
        let lane = &all.lanes[k];
        let own = lane
            .schema
            .rows
            .get(row)
            .filter(|_| row != lane.schema.lead);
        let beside = match (own, lane.reads) {
            (Some(name), _) => name.to_string(),
            (None, Some(under)) => format!("on {}", all.lanes[under].name),
            (None, None) if !self.wired => wires(),
            (None, None) => String::new(),
        };
        Line {
            beside,
            lead: row == lane.schema.lead,
            branch: true,
            ..self.line(all, a, Is::Items { analysis: k, row }, &lane.name)
        }
    }

    fn track(&self, all: &Of, a: usize, row: usize) -> Line {
        let k = all.stack[a];
        let lane = &all.lanes[k];
        let name = lane.schema.rows.get(row).map_or(&*lane.name, |name| name);
        self.line(all, a, Is::Items { analysis: k, row }, name)
    }

    fn bits(&self, all: &Of, a: usize, bits: usize) -> Line {
        let k = all.stack[a];
        let schema = &all.lanes[k].schema;
        let name = schema.bits_rows().nth(bits).unwrap_or("bits");
        self.line(all, a, Is::Bits { analysis: k, bits }, name)
    }
}

/// Draws the names column, `left` px wide, beside `rows`, each `lines`' top and height: the names, a
/// hairline under each row, and the trees' lines. `place` gives where the middle of a row's name goes
/// and how much of the column's right its marks take from it, or None for one that says its name itself.
pub(crate) fn names(
    text: &Text,
    left: f64,
    lines: &[Line],
    rows: &[(f64, f64)],
    place: impl Fn(&Line, (f64, f64)) -> Option<(f64, f64)>,
    s: f64,
    out: &mut Vec<Item>,
) {
    let rect = |y: f64, h: f64, paint, alpha| Item::Rect {
        x: 0.0,
        y: y * s,
        w: left * s,
        h: h * s,
        paint: Paint::Role(paint),
        alpha,
    };
    for (line, &(top, height)) in lines.iter().zip(rows) {
        if line.inner() {
            out.push(rect(top, height, "ink", plot::WASH / 2.0));
        }
        out.push(rect((top + height).round() - 1.0, 1.0, "hair", 1.0));
    }
    for (line, &(top, height)) in lines.iter().zip(rows) {
        let Some((middle, taken)) = place(line, (top, height)) else {
            continue;
        };
        let y = middle + 4.5;
        let mut x = line.left();
        let end = left - GAP - taken;
        let own = line.branch || matches!(line.is, Is::Planned(_));
        let ink = if own { "ink" } else { "ink-2" };
        let words = [
            (true, Face::Text600, NAME_PX, ink),
            (false, Face::Text400, BESIDE_PX, "ink-2"),
        ];
        for (name, face, px, ink) in words {
            let (room, measure) = ((end - x) as f32, |t: &str| text.width(face, px as f32, t));
            let shown = match name {
                true => elide_name(&line.name, room, 1, measure),
                false => elide(&line.beside, room, 2, measure),
            };
            let Some(shown) = shown else {
                continue;
            };
            if shown.is_empty() {
                continue;
            }
            let width = f64::from(measure(&shown));
            text.draw(face, &shown);
            out.push(Item::Text {
                x: x * s,
                y: y * s,
                face,
                size: px * s,
                paint: Paint::Role(ink),
                text: shown,
                squeeze: None,
            });
            x += width + GAP;
        }
    }
    let runs = tree(lines, rows);
    if !runs.is_empty() {
        let runs = (runs.into_iter())
            .map(|run| run.into_iter().map(|(x, y)| (x * s, y * s)).collect())
            .collect();
        out.push(Item::Path {
            runs,
            width: s,
            paint: Paint::Role("rule"),
            dash: None,
        });
    }
}

/// The lines that join the rows of each tree: from its first row down, a branch to each wire and
/// decoder, and to a decoder that stands on another from that one.
fn tree(lines: &[Line], rows: &[(f64, f64)]) -> Vec<Vec<(f64, f64)>> {
    let middle = |i: usize| (rows[i].0 + rows[i].1 / 2.0).round() + 0.5;
    let branch = |i: usize| lines[i].depth.filter(|_| lines[i].branch);
    let mut runs = vec![];
    for (i, line) in lines.iter().enumerate() {
        let Some(depth) = branch(i) else { continue };
        let x = TREE + depth as f64 * STEP + 0.5;
        let end = (x + REACH, middle(i));
        // The one before it at its depth, or what it stands on.
        let over = (0..i).rev().take_while(|&o| lines[o].of == line.of);
        let over = (over.filter_map(|o| Some((o, branch(o)?)))).find(|&(_, d)| d <= depth);
        runs.push(match over {
            Some((o, d)) if d == depth => vec![(x, middle(o)), (x, middle(i)), end],
            Some((o, _)) => vec![(x, middle(o) + CLEAR), (x, middle(i)), end],
            None => vec![(x, middle(i)), end],
        });
    }
    runs
}

/// Where the rows of analysis `k` lie among `lines`, laid out at `rects`.
pub(crate) fn places(k: usize, lines: &[Line], rects: &[(f64, f64)]) -> Places {
    let mut places = Places::default();
    for (line, &rect) in lines.iter().zip(rects) {
        let (at, n) = match line.is {
            Is::Items { analysis, row } if analysis == k => (&mut places.rows, row),
            Is::Bits { analysis, bits } if analysis == k => (&mut places.bits, bits),
            _ => continue,
        };
        if at.len() <= n {
            at.resize(n + 1, None);
        }
        at[n] = Some(rect);
    }
    places
}
