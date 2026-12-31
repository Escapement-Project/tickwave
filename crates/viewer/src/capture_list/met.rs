//! The edges that met as a recording of a merge was let go of: said beside how far it's moved, and kept
//! across the merge's previews.

use eframe::egui::{self, Align2, Rect, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2};
use escapement_tickwave_egui::{EdgeOf, Met, Palette};

use super::Shaping;
use crate::capture_words::{ticks_of, time_of};
use crate::lines::text_width;

/// A band's line of fields, and the line under it for these words where it is narrower than `ONE_LINE`
/// beside the names. In a wider one they stand right of the pill, `BESIDE` from it, with room for some
/// 23 characters at least.
pub(super) const LINE: f32 = 32.0;
const UNDER: f32 = 16.0;
const ONE_LINE: f32 = 780.0;
const BESIDE: f32 = 8.0;
const WORDS: f32 = 12.0;
const PAD: f32 = 6.0;

/// How tall a band is that goes on for `wide` beside the names. It has its second line whatever there
/// is to say, so that no row moves as edges meet and part.
pub(super) fn band(wide: f32) -> f32 {
    LINE + if wide < ONE_LINE { UNDER } else { 0.0 }
}

/// Two edges that met, by their channels' names in the merge, their ticks as times.
pub(super) struct MetFields([EdgeFields; 2]);

struct EdgeFields {
    channel: String,
    at: String,
    rises: bool,
}

impl Shaping {
    pub(super) fn met_fields(&self, g: usize) -> Option<MetFields> {
        let met = self.shape.met(g)?;
        let edge = |e: EdgeOf| EdgeFields {
            channel: self.name_of(e.channel).to_owned(),
            at: time_of(e.tick, self.timebase),
            rises: e.rises,
        };
        Some(MetFields([met.moved, met.onto].map(edge)))
    }

    /// `fields` in this merge; None where it hasn't both channels.
    pub(super) fn met_again(&self, MetFields(edges): &MetFields) -> Option<Met> {
        let edge = |e: &EdgeFields| {
            let rows = self.rows.iter().map(|r| r.channel);
            let mut channels = rows.chain(self.derived_in.iter().map(|d| d.channel));
            Some(EdgeOf {
                channel: channels.find(|&c| self.name_of(c) == e.channel)?,
                tick: ticks_of(&e.at, self.timebase).ok()??,
                rises: e.rises,
            })
        };
        let [moved, onto] = edges.each_ref().map(edge);
        Some(Met {
            moved: moved?,
            onto: onto?,
        })
    }

    /// Channel `channel`'s name in the merge.
    fn name_of(&self, channel: usize) -> &str {
        if let Some(row) = self.rows.iter().find(|r| r.channel == channel) {
            return &row.source;
        }
        let derived = self.derived_in.iter().find(|d| d.channel == channel);
        derived.map_or("", |d| d.name.as_str())
    }

    /// What it is called: as it is shown, and in full.
    pub(super) fn called_of(&self, channel: usize) -> [&str; 2] {
        if let Some(row) = self.rows.iter().find(|r| r.channel == channel) {
            return [self.shown(row), row.called()];
        }
        let typed = self.added.iter().find(|(c, _)| *c == channel);
        let typed = typed.and_then(|(_, to)| to.as_deref());
        [typed.unwrap_or(self.name_of(channel)); 2]
    }
}

/// Says that `met`, whose channels are called `shown` and in full `whole`, on `band` right of its
/// `pill`, or under that where the band has a line for it.
pub(super) fn show(
    ui: &mut Ui,
    p: &Palette,
    (met, [shown, whole]): (Met, [[&str; 2]; 2]),
    (band, pill): (Rect, Rect),
) {
    let font = egui::FontId::new(WORDS, p.figures.family.clone());
    let under = band.height() > LINE;
    let room = match under {
        true => band.with_min_y(band.top() + LINE),
        false => band.with_min_x(pill.right() + BESIDE),
    };
    let called = |[moved, onto]: [&str; 2]| {
        met.words(|c| if c == met.moved.channel { moved } else { onto }.to_owned())
    };
    // The font's characters are all as wide.
    let most = (room.width() - 2.0 * PAD) / text_width(ui, "0", &font);
    let least = called(["", ""]).chars().count();
    let shorter = shorter(shown, (most as usize).saturating_sub(least));
    let words = called(shorter.each_ref().map(String::as_str));
    let words = ui.painter().layout_no_wrap(words, font, p.ink_2);
    let size = words.size() + vec2(2.0 * PAD, 0.0);
    let at = match under {
        true => Align2::CENTER_CENTER.anchor_size(pos2(pill.center().x, room.center().y), size),
        false => Align2::LEFT_CENTER.anchor_size(room.left_center(), size),
    };
    let r = ui.interact(at, ui.scope_id().with("met"), Sense::hover());
    let whole = called(whole);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &whole));
    ui.painter().rect_filled(at, 4.0, p.surface);
    let from = at.min + Vec2::new(PAD, 0.0);
    ui.painter().galley(from, words, p.ink_2);
    if called(shorter.each_ref().map(String::as_str)) != whole {
        r.on_hover_text(whole);
    }
}

/// `names` in `room` characters, each cut only where it's longer than its half of them and the other
/// leaves it no more.
fn shorter(names: [&str; 2], room: usize) -> [String; 2] {
    let [a, b] = names.map(|n| n.chars().count());
    let half = room / 2;
    let shares = [
        room.saturating_sub(b).max(room - half),
        room.saturating_sub(a).max(half),
    ];
    let cut = |k: usize| {
        let (name, most) = (names[k], shares[k]);
        match name.chars().count() > most {
            true => (name.chars().take(most.saturating_sub(1)))
                .chain(['\u{2026}'])
                .collect(),
            false => name.to_owned(),
        }
    };
    [cut(0), cut(1)]
}
