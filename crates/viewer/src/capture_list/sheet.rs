//! What a channel's own name drops down at its row while a capture is shaped: how far the channel is
//! moved, the span kept of it and its unit; or for one worked out here, from what, and its Remove.
//! While it is open, the channel has ends of its own to drag in the view.

use eframe::egui::{Align2, Context, Id, Key, Label, Rect, Response, RichText, TextEdit, Ui};
use escapement_tickwave_egui::sheet::{Sheet, Stands};
use escapement_tickwave_egui::{Palette, Rooms};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::{Row, Shaping, in_unit, say_unreadable};
use crate::capture_words::{channel_about, remove_label};
use crate::keys::{self, VIEWS};
use crate::lines::named;
use crate::look;

/// What the sheet asked of a channel worked out here.
pub enum AtSheet {
    /// It was taken away.
    Removed(usize),
    /// Other levels for a digital one.
    Levels(usize),
}

/// A time's field: its words, what a screen reader calls it of the channel `name`, and what it says
/// while it is empty.
type Time = (Marked, fn(&str) -> String, Option<Marked>);

const TIMES: [Time; 3] = [
    (
        tr_mark!("Moved by"),
        |name| tr!("Move {name} by", name),
        None,
    ),
    (
        tr_mark!("Keep from"),
        |name| tr!("Keep {name} from", name),
        Some(tr_mark!("its start")),
    ),
    (
        tr_mark!("Keep to"),
        |name| tr!("Keep {name} to", name),
        Some(tr_mark!("its end")),
    ),
];

/// The sheet that is open, and what it stands by as that was last drawn.
pub(super) struct Opened {
    pub channel: usize,
    by: Response,
    at: Rect,
    view: InView,
}

/// Where a press or the focus leaves the sheet open: all of the view, to drag the channel, its ends and
/// the window.
#[derive(Clone)]
pub(super) struct InView {
    places: [Rect; 2],
    /// What the list has at the rows and the heads.
    but: Vec<Rect>,
}

impl InView {
    /// Of the graph drawn in `all`, with its `rooms` and its names left of `names`.
    pub fn new(all: Rect, rooms: &Rooms, names: f32) -> Self {
        let left = Rect::from_x_y_ranges(all.left()..=names, rooms.shows.y_range());
        let heads = rooms.heads.iter().map(|h| h.rect.with_max_x(names));
        Self {
            places: [all.with_min_x(names - BARS), left],
            but: rooms.rows.iter().map(|&(_, r)| r).chain(heads).collect(),
        }
    }
}

/// How far left of the plot a bar at its start reaches.
const BARS: f32 = 12.0;

fn id() -> Id {
    Id::unique("a channel of a capture")
}

impl Shaping {
    /// The channel whose ends stand in its row: the one whose sheet is open.
    pub(super) fn cut(&self) -> Option<usize> {
        let channel = self.opened.as_ref()?.channel;
        let row = self.rows.iter().find(|r| r.channel == channel)?;
        row.derived.is_none().then_some(channel)
    }

    /// Has `channel`'s sheet stand at its row in the frames to come: `by`, its own name, has the focus
    /// once it is shut, `at` is the row's room. Where that name was `pressed`, opens it, or
    /// shuts it where it is open.
    pub(super) fn sheet_at(
        &mut self,
        channel: usize,
        (by, at, view): (Response, Rect, InView),
        pressed: bool,
    ) {
        if pressed {
            by.ctx.request_repaint();
            if self.opened.take().is_some_and(|was| was.channel == channel) {
                return by.request_focus();
            }
        }
        self.opened = Some(Opened {
            channel,
            by,
            at,
            view,
        });
    }

    /// Shows the sheet that is open, `idle` where it takes changes, before the graph is drawn, which
    /// would have its Escape; `trimmed` where the graph has a trim that it takes back.
    pub fn show_sheet(
        &mut self,
        ctx: &Context,
        p: &Palette,
        (idle, trimmed): (bool, bool),
    ) -> Option<AtSheet> {
        let opened = self.opened.take()?;
        let r = (self.rows.iter()).position(|r| r.channel == opened.channel)?;
        let (mut open, mut left, mut removes, mut changes) = (true, false, false, false);
        let mut about = self.about(&self.rows[r]);
        let own = self.shown_own(&self.rows[r]).to_owned();
        let row = &mut self.rows[r];
        if own != row.own {
            about = format!("{}\n{about}", row.own);
        }
        let escaped = ctx.input(|i| i.key_pressed(Key::Escape));
        let sheet = Sheet::new(id(), &opened.by, look::titled(&own))
            .stands(opened.at, Stands::Under)
            .keeps(&opened.view.places, &opened.view.but)
            .undoes(trimmed);
        sheet.show(ctx, p, &mut open, |ui| {
            if !idle {
                ui.disable();
            }
            ui.add(Label::new(look::quiet(ui, about)).wrap());
            ui.spacing_mut().item_spacing.y = look::FIELDS_APART;
            if row.derived.is_none() {
                left = fields(ui, p, row);
                return;
            }
            ui.horizontal(|ui| {
                if !row.analog {
                    let change = ui.button(tr!("Change its levels\u{2026}"));
                    named(
                        ui,
                        &change,
                        &tr!("Change the levels of {name}", name = row.source),
                    );
                    changes = change.clicked();
                }
                let remove = ui.button(tr!("Remove"));
                named(ui, &remove, &remove_label(&row.source));
                removes = remove.clicked();
            });
        });
        // As typed until the field is left, which the sheet's end does too, but not by Escape.
        let typed = row.times != row.written;
        if !open && escaped {
            self.write_times();
        } else if left || (!open && typed) {
            self.take_times(r);
        }
        if removes {
            return self.take_away(r).map(AtSheet::Removed);
        }
        if changes {
            return Some(AtSheet::Levels(opened.channel));
        }
        if open {
            self.opened = Some(opened);
        }
        None
    }

    /// What `row`'s channel is: for one worked out here, from what, by the names typed.
    fn about(&self, row: &Row) -> String {
        if let Some(derived) = &row.derived {
            let of = |source: &str| self.rows.iter().find(|r| r.source == source);
            let shown = |source: &str| of(source).map_or(source, |r| self.shown(r)).to_owned();
            let unit = of(&derived.operands()[0]).map_or("", Row::saved_unit);
            return in_unit(derived.renamed("", shown), unit).about();
        }
        match self.edges.get(row.channel) {
            Some(&Some(edges)) => channel_about(false, Some(edges)),
            _ => row.about.clone(),
        }
    }
}

/// How far the channel of `row` is moved, what is kept of it and its unit. Whether a time was left
/// with other text than it had.
fn fields(ui: &mut Ui, p: &Palette, row: &mut Row) -> bool {
    let mut left = false;
    for (i, (words, called, empty)) in TIMES.into_iter().enumerate() {
        let edit = TextEdit::singleline(&mut row.times[i]).font(p.figures.clone());
        let hint = RichText::new(empty.map_or("0", of)).font(p.figures.clone());
        let edit = edit.hint_text(hint).align(Align2::LEFT_CENTER);
        let edit = look::field(ui, of(words), edit);
        named(ui, &edit, &called(&row.source));
        say_unreadable(ui, &edit, row.unreadable[i]);
        if edit.lost_focus() {
            left |= row.times[i] != row.written[i];
            if VIEWS.pressed(ui.ctx(), keys::FORM, Key::Enter) {
                edit.request_focus();
            }
        }
    }
    if row.analog {
        let edit = TextEdit::singleline(&mut row.unit).hint_text(tr!("none"));
        look::field(ui, tr!("Unit"), edit);
    }
    left
}
