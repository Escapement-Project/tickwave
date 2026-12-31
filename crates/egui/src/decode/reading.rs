//! A decode's rows as an article has them (`article::Article`), after the web's in a page's: the wires
//! always have rows, and where an item is cited, its row stands alone with the wires it was read from
//! and its bits, over a line that shows the rest and puts it away again.

use egui::style::ScrollAnimation;
use egui::{Rect, Role, Sense, Ui, WidgetInfo, vec2};
use escapement_tickwave_decode::citation;
use escapement_tickwave_present::decoding::{Hit, SearchFor};
use escapement_tickwave_present::rows::{Row, Top};
use escapement_tickwave_words::{tr, tr_n};

use super::rows::Of;
use super::{Decode, DecodeState, Phase};
use crate::cells::{self, Cell};
use crate::column;
use crate::graph::Graph;
use crate::palette::Palette;

/// What an article's rows are laid out by; a view's own has none of it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Reading {
    pub on: bool,
    pub cited: Option<Cited>,
    /// Where the line was when it was pressed, which it is to stay at, and how far it is from there.
    pressed: Option<f32>,
    moved: f32,
}

/// The row of an item cited: its analysis, by its id, and the row among that one's; and whether the
/// reader has every row of its group shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cited {
    pub id: String,
    pub row: usize,
    pub all: bool,
}

impl Reading {
    /// Whether the rows are those of an item cited of the analysis `id`, the others put away.
    pub(super) fn cites(&self, id: &str) -> bool {
        self.cited.as_ref().is_some_and(|c| !c.all && c.id == id)
    }

    /// Scrolls what `ui` lies in by as much as the line pressed has moved, so that it stands where it
    /// was as the rows come and go. Any area that scrolls and is drawn in `ui` before its end takes the
    /// scroll in place of that one: this comes after them.
    #[cfg_attr(
        not(feature = "article"),
        expect(dead_code, reason = "only an article cites")
    )]
    pub(crate) fn stay(&mut self, ui: &Ui) {
        let by = std::mem::take(&mut self.moved);
        if by != 0.0 {
            ui.scroll_with_delta_animation(vec2(0.0, by), ScrollAnimation::none());
            ui.ctx()
                .request_discard("the line for the rest of the rows stays where it was pressed");
        }
    }

    /// Has the rows of `graph` in their places at once where a press brought them or took them away:
    /// easing there they would take the line from under the pointer.
    pub(super) fn places<'a>(&self, graph: Graph<'a>) -> Graph<'a> {
        match self.pressed {
            Some(_) => graph.motion(false),
            None => graph,
        }
    }
}

impl DecodeState {
    /// Whether the decoder `id` shows more than the row that stands for it.
    pub(super) fn opens(&self, id: &str) -> bool {
        self.reading.cites(id) || self.opened.has(id)
    }
}

/// The line that puts the rest of a group's rows away again, where `top` is that of the item `cited` by
/// its analysis's place and the reader has them all.
pub(super) fn fewer(top: &Top, cited: Option<(usize, &Cited)>) -> Option<Row> {
    let (a, cited) = cited?;
    let here = matches!(top, Top::Group(all) if all.contains(&a));
    (here && cited.all).then(|| Row::More {
        analyses: Vec::new(),
        wires: Vec::new(),
    })
}

/// The line `row` in `cell`, where it is one that shows the rest of a cited item's group: how many rows
/// it leaves out and their names, or that a press puts them away again. It stays where it was pressed
/// (`Reading::stay`).
pub(super) fn more(
    ui: &mut Ui,
    p: &Palette,
    of: &Of<'_>,
    (row, cell): (&Row, Rect),
    state: &mut DecodeState,
) {
    let (Row::More { analyses, wires }, Some(cited)) = (row, &mut state.reading.cited) else {
        return;
    };
    // The rows that came may have put it out of sight.
    if let Some(was) = state.reading.pressed.take() {
        state.reading.moved = was - cell.center().y;
    }
    if !cell.intersects(ui.clip_rect()) {
        return;
    }
    let wires = wires.iter().map(|&c| of.name(c).shown);
    let decoders = analyses.iter().map(|&k| of.r.lanes[k].name.as_str());
    let names: Vec<&str> = wires.chain(decoders).collect();
    let says = match cited.all {
        true => tr!("Fewer").to_owned(),
        false => tr_n!(names.len(), "{n} more", n = names.len()),
    };
    let r = ui.interact(
        cell,
        ui.make_persistent_id("tickwave every row"),
        Sense::click(),
    );
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tr!("Every row")));
    (ui.ctx()).accesskit_node_builder(r.id, |node| node.set_expanded(cited.all));
    if r.hovered() {
        ui.painter().rect_filled(cell, 4.0, p.wash);
    }
    cells::ring(ui, p, &r);
    let at = column::chevron_rect(cell).center();
    cells::chevron(ui.painter(), at, cited.all, p.ink);
    let line = Cell {
        rect: cell,
        y: cell.center().y,
        inset: 0.0,
        folds: true,
        right: cells::reads_to(cell.x_range()),
        name: &says,
        ink: p.ink,
        quiet: &names.join(", "),
        reading: &[],
    };
    line.paint(ui.painter(), p);
    if r.clicked() {
        cited.all = !cited.all;
        let id = cited.id.clone();
        state.reading.pressed = Some(cell.center().y);
        state.opened.turn(&id, true);
        ui.ctx().request_repaint();
    }
    r.on_hover_text(match state.reading.cited.as_ref().is_some_and(|c| c.all) {
        true => tr!("Put the others away"),
        false => tr!("Show them all"),
    });
}

#[cfg_attr(
    not(feature = "article"),
    expect(dead_code, reason = "only an article cites")
)]
impl Decode {
    /// The citation of the first error of the recording.
    pub(crate) fn first_error(&self) -> Option<String> {
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let Hit::Item(k, error) = r.search(SearchFor::Errors)?.rows(None).next()? else {
            return None;
        };
        let lane = r.lanes.get(k)?;
        Some(citation(r.host.name(lane.id), &lane.schema, &error.id))
    }

    /// Has the row of the item selected in `state` show: where `cites`, or one is cited already, alone
    /// with what it was read from; else among its decoder's own.
    pub(crate) fn bring_row(&self, state: &mut DecodeState, cites: bool) {
        let Some((k, item)) = state.chosen.selected else {
            return;
        };
        let g = self.lock();
        let Phase::Running(r) = &g.phase else {
            return;
        };
        let Some(lane) = r.lanes.get(k) else {
            return;
        };
        let id = r.host.name(lane.id);
        let row = lane
            .schema
            .kind(item.kind)
            .map_or(lane.schema.lead, |k| k.row);
        let cited = (state.reading.cited.as_ref()).filter(|c| !cites && !c.all);
        match cited {
            Some(c) if c.id == id && c.row == row => {}
            None if !cites => {
                if row != lane.schema.lead {
                    state.opened.turn(id, true);
                }
            }
            _ => {
                state.reading.cited = Some(Cited {
                    id: id.to_owned(),
                    row,
                    all: false,
                });
            }
        }
    }
}
