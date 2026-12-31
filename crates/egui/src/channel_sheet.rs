//! The sheet at a channel's name (`Graph::name_buttons`): the whole of the channel drawn small, beside
//! how far its values go or how many edges it has, over what can be done with its row, which a host's
//! menu has in the same words (`ChannelRow::entries`).

use std::borrow::Cow;

use egui::{Align, Context, FontId, Label, Layout, Response, RichText, Sense, Ui, UiBuilder, vec2};
use escapement_tickwave_view::ChannelKind;
use escapement_tickwave_view::readouts::format_count;
use escapement_tickwave_words::{Marked, of, tr, tr_in, tr_mark, tr_n};

use crate::graph::{Place, Placing, Share, Shown};
use crate::icons::Mark;
use crate::layout::{Name, Names};
use crate::palette::Palette;
use crate::pictures::Pictures;
use crate::sheet::{Back, Entry, Sheet, group};
use crate::viewer::{Viewer, valued};

const WIDE: f32 = 300.0;
/// A channel's picture, the least room for its figures from the start, and how far those are from it.
const TALL: f32 = 44.0;
const FIGURES: f32 = 78.0;
const APART: f32 = 10.0;
const FIGURE: f32 = 12.0;
/// Between a channel's name and its picture.
const UNDER: f32 = 2.0;

const HIDES: Marked = tr_mark!("+ Row brings it back");
const ONLY: Marked = tr_mark!("the only row");
const TAKES_OUT: Marked = tr_mark!("It's worked out from other channels, which stay as they are");

/// A row of a graph as its sheet and a host's menu have it: where it is and what it shows from
/// `ChannelRow::of`, and the rest as the host says, whose own that is.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ChannelRow<'r> {
    /// What the row is called, and that with its channels' whole names.
    pub name: Cow<'r, str>,
    pub whole: Cow<'r, str>,
    /// Its channels, an overlaid row's in its order, each with its name.
    pub channels: Vec<(usize, Name<'r>)>,
    /// Where it stands among the others.
    pub place: Option<&'r Place>,
    /// Whether no other row shows, so that it can't be hidden.
    pub only: bool,
    /// Whether its scale is another than the whole recording's; None where the reader can't set it.
    pub zoomed: Option<bool>,
    /// What it can share a row with, and what can be taken out of it (`Graph::shares`).
    shares: Vec<RowEntry<'r>>,
    /// Whether a row of how long each pulse lasts is under it (`Lengths::shows`); None where it can
    /// have none.
    pub lengths: Option<bool>,
    /// What there are several of in it to lay over one another: "every rise of SCL" (`Lays::every`), by
    /// the name the channel shows under and by its whole one.
    pub every: Option<[String; 2]>,
    /// For a channel worked out from others: whether it can be taken out of the recording, or why not
    /// now. None for one that is recorded.
    pub out: Option<Result<(), &'r str>>,
    /// For a row of analog channels: whether a digital one can be made from each
    /// (`Graph::two_levels`), or why not now. None where the host makes none.
    pub digital: Option<Result<(), &'r str>>,
    /// For a digital channel made so: what from and at which levels, in words, and whether these can
    /// change, or why not now.
    pub levels: Option<(Cow<'r, str>, Result<(), &'r str>)>,
}

/// What the reader has done with a row, by its sheet or its menu, for the host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RowWay {
    /// Its scale to fit what the window shows (`Y::Fit`), or with false the whole recording's.
    Fit(bool),
    /// As `Shown::share`.
    Share(Share),
    /// A row of how long each pulse lasts under it (`Lengths::show`), or none.
    Lengths(bool),
    /// `ChannelRow::every` of its channel over the others (`Lays::lay`).
    Lay,
    Place(Placing),
    Hide,
    /// A digital channel made from this analog one (`TwoLevels::new`).
    Digital(usize),
    /// Other levels for a digital channel made so (`TwoLevels::changes`).
    Levels,
    /// A channel out of the recording, or a decoder with every one that reads it.
    TakeOut,
    /// A decoder's settings (`DecodeState::set_up`).
    Settings,
    /// A decoder's wires and its other rows shown (`DecodeState::unfold`), or with false folded away.
    Open(bool),
    /// The list of what a decoder found, or with false none.
    List(bool),
}

/// One thing that can be done with a row.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RowEntry<'r> {
    pub mark: Mark,
    pub words: Cow<'r, str>,
    /// Those words with a channel's whole name, where they have a shorter one: said in their place, and
    /// shown on hover.
    pub whole: Option<String>,
    /// What it does where its words don't say.
    pub says: Option<Cow<'r, str>>,
    /// None where it can't be done now.
    pub way: Option<RowWay>,
    /// Why not, where that isn't plain to see.
    pub off: Option<&'r str>,
    /// The sheet stays open for more of the same.
    pub(crate) stays: bool,
}

impl<'r> ChannelRow<'r> {
    /// The row that shows `channel` in the graph that drew `shown`, each channel by its name in `names`
    /// (`Viewer::names`). None where it has no row, or only a decoder's that it is folded away under.
    pub fn of(shown: &'r Shown, channel: usize, names: &'r Names) -> Option<Self> {
        let overlaid = shown.column.overlaid.iter();
        let overlaid = overlaid.into_iter().find(|(_, of)| of.contains(&channel));
        let (name, channels) = match overlaid {
            Some((label, of)) => (label.as_str(), of.clone()),
            None => (names.of(channel).shown, vec![channel]),
        };
        let joined = |by: fn(Name<'r>) -> &'r str| {
            let of = channels.iter().map(|&c| by(names.of(c)));
            of.collect::<Vec<_>>().join(" / ")
        };
        // One with a label of its own has no name to shorten.
        let whole = match joined(|n| n.shown) == name {
            true => joined(|n| n.whole).into(),
            false => name.into(),
        };
        let shows = |c: &usize| channels.contains(c);
        if !shown
            .rows
            .iter()
            .any(|(c, _)| c.as_ref().is_some_and(shows))
        {
            return None;
        }
        Some(Self {
            name: name.into(),
            whole,
            place: shown.place_of(channel),
            only: shown.channels.iter().all(|(c, _)| shows(c)),
            shares: shares(&shown.column.analog, &channels, names),
            channels: channels.into_iter().map(|c| (c, names.of(c))).collect(),
            zoomed: None,
            lengths: None,
            every: None,
            out: None,
            digital: None,
            levels: None,
        })
    }

    /// What can be done with it, in the order and the groups its sheet has them in.
    pub fn entries(&self) -> Vec<Vec<RowEntry<'_>>> {
        let fit = self.zoomed.map(|zoomed| {
            let words = match zoomed {
                true => tr!("Back to the whole scale"),
                false => tr!("Fit its values to the window"),
            };
            RowEntry {
                stays: true,
                ..RowEntry::new(Mark::Scale, words, RowWay::Fit(!zoomed))
            }
        });
        let lengths = self.lengths.map(|has| {
            let words = crate::lengths::words(has);
            RowEntry {
                stays: true,
                ..RowEntry::new(Mark::Lasts, words, RowWay::Lengths(!has))
            }
        });
        let lay = self.every.as_ref().map(|every| {
            let [words, whole] =
                (every.each_ref()).map(|e| tr!("Lay {every} over the others", every = e));
            RowEntry::naming(Mark::Laid, [words, whole], RowWay::Lay)
        });
        let hide = RowEntry {
            way: (!self.only).then_some(RowWay::Hide),
            off: self.only.then_some(of(ONLY)),
            ..hides()
        };
        let may = |entry: RowEntry<'r>, can: Result<(), &'r str>| RowEntry {
            way: entry.way.filter(|_| can.is_ok()),
            off: can.err(),
            ..entry
        };
        let change = self.levels.as_ref().map(|&(_, can)| {
            let entry = RowEntry::new(
                Mark::Levels,
                tr!("Change its levels\u{2026}"),
                RowWay::Levels,
            );
            may(entry, can)
        });
        let out = self.out.map(|can| {
            let entry = RowEntry::new(Mark::Bin, tr!("Take it out"), RowWay::TakeOut);
            let says = Some(of(TAKES_OUT).into());
            may(RowEntry { says, ..entry }, can)
        });
        let rest = placed(self.place).chain([hide]).chain(change).chain(out);
        let digital = self.digital.map(|can| {
            let of = |&(channel, Name { shown, whole }): &(usize, Name<'_>)| {
                let words = [shown, whole].map(|name| tr!("Digital from {name}\u{2026}", name));
                let entry = RowEntry::naming(Mark::Levels, words, RowWay::Digital(channel));
                may(entry, can)
            };
            self.channels.iter().map(of).collect()
        });
        let alone = |entry: Option<RowEntry<'r>>| entry.into_iter().collect::<Vec<_>>();
        let groups = [
            alone(fit),
            self.shares.clone(),
            alone(lengths),
            alone(lay),
            rest.collect(),
            digital.unwrap_or_default(),
        ];
        groups
            .into_iter()
            .filter(|group| !group.is_empty())
            .collect()
    }
}

/// For the row of `channels` among the `analog` ones: to be in one row with the nearest over it and
/// under it, and each channel but its first out of it.
fn shares<'r>(analog: &[(String, usize)], channels: &[usize], names: &Names) -> Vec<RowEntry<'r>> {
    let both = |c: usize| {
        let Name { shown, whole } = names.of(c);
        [shown, whole]
    };
    let Some(at) = analog.iter().position(|(_, c)| channels.contains(c)) else {
        return Vec::new();
    };
    let near = [at.checked_sub(1), Some(at + 1)].into_iter().flatten();
    let near = near.filter_map(|k| analog.get(k)).map(|(name, onto)| {
        let (from, onto) = (analog[at].1, *onto);
        // An overlaid row goes by its own label.
        let named = if name == names.of(onto).shown {
            both(onto)
        } else {
            [&**name; 2]
        };
        let words = named.map(|name| tr!("Put it in one row with {name}", name));
        (Mark::Together, words, Share::Join { from, onto })
    });
    let out = channels.iter().skip(1).map(|&c| {
        let words = both(c).map(|name| tr!("Give {name} a row of its own", name));
        (Mark::Apart, words, Share::Split(c))
    });
    (near.chain(out))
        .map(|(mark, words, share)| RowEntry::naming(mark, words, RowWay::Share(share)))
        .collect()
}

/// What hides a row.
pub(crate) fn hides<'r>() -> RowEntry<'r> {
    RowEntry {
        says: Some(of(HIDES).into()),
        ..RowEntry::new(Mark::Hide, tr!("Hide it"), RowWay::Hide)
    }
}

/// What moves rows that stand at `place` among the others.
pub(crate) fn placed<'r>(place: Option<&Place>) -> impl Iterator<Item = RowEntry<'r>> {
    let marks = [Mark::Up, Mark::Lower, Mark::Pin];
    let ways = place.into_iter().flat_map(Place::ways).zip(marks);
    ways.map(|((words, placing), mark)| RowEntry {
        way: placing.map(RowWay::Place),
        stays: true,
        ..RowEntry::new(mark, words, RowWay::Hide)
    })
}

/// Lays `entries` out in a sheet, as a group. What the reader asked for by one.
pub(crate) fn asked(ui: &mut Ui, p: &Palette, entries: Vec<RowEntry<'_>>) -> Option<RowWay> {
    group(ui, p, |ui| {
        let pressed = entries.into_iter().filter(|entry| entry.show(ui, p));
        pressed.filter_map(|entry| entry.way).last()
    })
}

impl RowEntry<'_> {
    pub(crate) fn new(mark: Mark, words: &'static str, way: RowWay) -> Self {
        Self {
            mark,
            words: words.into(),
            whole: None,
            says: None,
            way: Some(way),
            off: None,
            stays: false,
        }
    }

    /// One whose words have a channel's name in them, as shown and whole.
    fn naming(mark: Mark, [words, whole]: [String; 2], way: RowWay) -> Self {
        Self {
            whole: (whole != words).then_some(whole),
            words: words.into(),
            ..Self::new(mark, "", way)
        }
    }

    /// Lays it out in a sheet. Whether it was pressed.
    fn show(&self, ui: &mut Ui, p: &Palette) -> bool {
        let entry = Entry::new(self.mark, &self.words)
            .whole(self.whole.as_deref())
            .says(self.says.as_deref())
            .off(self.off)
            .waits(self.way.is_none() && self.off.is_none());
        if self.stays { entry.stays() } else { entry }.show(ui, p)
    }
}

/// The sheet, which its host keeps from frame to frame.
#[derive(Debug, Default)]
pub struct ChannelSheet {
    open: Option<Open>,
    back: Back,
}

#[derive(Debug)]
struct Open {
    channel: usize,
    /// The name that opened it, as last laid out.
    by: Response,
    pictures: Pictures,
    /// How wide the widest figures have been.
    figures: f32,
}

impl ChannelSheet {
    /// Drops it down from `by`, the name of `channel`'s row (`Shown::name_pressed`), or shuts it where
    /// that has it open.
    pub fn toggle(&mut self, channel: usize, by: &Response) {
        let was = self.open.take();
        if was.is_some_and(|open| open.channel == channel) {
            by.request_focus();
            return;
        }
        self.open = Some(Open {
            channel,
            by: by.clone(),
            pictures: Pictures::default(),
            figures: FIGURES,
        });
    }

    /// The channel it is about, while it is open.
    pub fn channel(&self) -> Option<usize> {
        self.open.as_ref().map(|open| open.channel)
    }

    /// Shows it while it is open, for `row`, its channel's as it is now: it shuts where that is None.
    /// What the reader asked of the row. Call it in every frame, before the graph, which would take its
    /// Escape.
    pub fn show(
        &mut self,
        ctx: &Context,
        p: &Palette,
        viewer: &Viewer,
        row: Option<&ChannelRow<'_>>,
    ) -> Option<RowWay> {
        self.back.give(ctx);
        let mut open = self.open.take()?;
        let row = row?;
        if let Some(by) = ctx.read_response(open.by.id) {
            open.by = by;
        }
        let (by, mut stays) = (open.by.clone(), true);
        let sheet = Sheet::new(by.id.with("tickwave channel"), &by, &*row.name).wide(WIDE);
        let asked = sheet.show(ctx, p, &mut stays, |ui| {
            for channel in &row.channels {
                open.whole(ui, p, viewer, (*channel, row));
            }
            ui.spacing_mut().item_spacing.y = 6.0;
            let groups = row.entries().into_iter();
            groups.filter_map(|entries| asked(ui, p, entries)).last()
        });
        match stays {
            true => self.open = Some(open),
            false => self.back.shut(ctx, &by),
        }
        let asked = asked.flatten();
        if asked.is_some() {
            ctx.request_repaint();
        }
        asked
    }
}

impl Open {
    /// The whole of `channel` of `row`, and beside it how far its values go, or how many edges it has.
    fn whole(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        viewer: &Viewer,
        ((channel, name), row): ((usize, Name<'_>), &ChannelRow<'_>),
    ) {
        let facts = viewer.facts();
        let Some(info) = facts.channels.get(channel) else {
            return;
        };
        let named = row.channels.len() > 1 || name.whole != row.name;
        let named = named.then(|| name.whole.to_owned());
        let recorded =
            (name.whole != info.name).then(|| tr!("recorded as {name}", name = info.name));
        let said: Vec<String> = named.into_iter().chain(recorded).collect();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = UNDER;
            if !said.is_empty() {
                let said = RichText::new(said.join(", ")).color(p.ink_2);
                ui.add(Label::new(said).wrap());
            }
            if let Some((levels, _)) = &row.levels {
                ui.add(Label::new(RichText::new(&**levels).color(p.ink_2)).wrap());
            }
            let size = vec2(ui.available_width(), TALL);
            let (rect, trace) = ui.allocate_exact_size(size, Sense::hover());
            let (at, beside) = rect.split_left_right_at_x(rect.right() - self.figures - APART);
            let stretch = 0..facts.length;
            let of_all = (channel, stretch);
            let pictures = &mut self.pictures;
            let reach = pictures.draw(ui, (trace.id, at), viewer, of_all, None, p);
            let figures = match info.kind {
                ChannelKind::Digital => {
                    let edges = viewer.recording(|r| r.edge_total(channel));
                    edges.map(edges_said).into_iter().collect()
                }
                _ => reach.map_or_else(Vec::new, |(least, greatest)| {
                    let ends = [greatest, least].map(|v| valued(info, v));
                    ends.into_iter().flatten().collect()
                }),
            };
            let layout = Layout::top_down(Align::Max).with_main_justify(false);
            let mut beside = ui.new_child(UiBuilder::new().max_rect(beside).layout(layout));
            self.figures = self.figures.max(lay_figures(&mut beside, p, figures));
        });
    }
}

fn edges_said(edges: u64) -> String {
    match edges {
        0 => tr_in!("a channel with no edges", "still").to_owned(),
        n => tr_n!(n, "{n} edge", "{n} edges", n = format_count(n as i64)),
    }
}

/// Lays out `figures`, one about the middle, or the first at the top and the last at the foot. How wide
/// the widest is.
fn lay_figures(ui: &mut Ui, p: &Palette, figures: Vec<String>) -> f32 {
    ui.spacing_mut().item_spacing.y = 0.0;
    let font = FontId::new(FIGURE, p.figures.family.clone());
    let line = ui.fonts_mut(|f| f.row_height(&font));
    let rest = TALL - figures.len() as f32 * line;
    let (before, between) = match figures.len() {
        1 => (rest / 2.0, 0.0),
        _ => (0.0, rest),
    };
    ui.add_space(before);
    let mut wide = 0.0_f32;
    for (k, figure) in figures.into_iter().enumerate() {
        ui.add_space(if k > 0 { between } else { 0.0 });
        let figure = RichText::new(figure).font(font.clone()).color(p.ink);
        wide = wide.max(ui.add(Label::new(figure).extend()).rect.width());
    }
    wide
}
