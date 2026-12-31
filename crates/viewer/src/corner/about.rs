//! What the recording is, which its name drops down, over what can be done with it.

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    Align, CollapsingHeader, Context, FontId, Label, Layout, Rect, Response, RichText, TextStyle,
    Ui, WidgetText, vec2,
};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::sheet::{Sheet, Stands};
use escapement_tickwave_words::{Marked, tr, tr_mark};

use super::{Dropped, Of, entries};
use crate::command::Command;
use crate::facts::{self, Name};
use crate::lines::text_width;
use crate::look;

/// The label of when a program last read what the window shows.
pub const READ_BY: Marked = tr_mark!("Read by programs");
const ID: Marked = tr_mark!("Content id");
/// The rows whose values are figures alone, set in the figures font.
const FIGURES: [Marked; 3] = [tr_mark!("Length"), tr_mark!("One tick"), tr_mark!("Size")];
/// Between a label and its value, and between the rows.
const ACROSS: f32 = 14.0;
const DOWN: f32 = 6.0;
/// The most of the width that the labels take.
const LABELS: f32 = 0.4;

pub fn show(
    ctx: &Context,
    palette: &Palette,
    (by, at, open): (&Response, Rect, &mut bool),
    of: &mut Of<'_>,
    pressed: &mut Vec<Command>,
) {
    let file = of.capture.name();
    let sheet = Sheet::new(Dropped::About.id(), by, look::titled(&file));
    let sheet = sheet.stands(at, Stands::Beside);
    sheet.show(ctx, palette, open, |ui| {
        let capture = &mut *of.capture;
        let what = capture.described();
        let brief = facts::brief(what, &capture.notes_counted());
        listed(ui, palette, &brief);
        if let Some(line) = capture.decoded_from() {
            let said = ui.add(Label::new(figured(&line.said, ui, palette)).wrap());
            said.on_hover_text(line.worker);
        }
        let idle = !capture.saving();
        if let Some(shaping) = capture.stage.shaping_mut() {
            ui.add_enabled_ui(idle, |ui| shaping.storing(ui));
        }
        let what = capture.described();
        let all = RichText::new(tr!("All details")).color(palette.ink);
        CollapsingHeader::new(all).show_unindented(ui, |ui| {
            let mut all = facts::rows(what);
            all.push((Name::Ours(READ_BY), of.read.line.clone()));
            listed(ui, palette, &all);
        });
        entries::show(ui, palette, by.id, (capture, of.off, of.listed), pressed);
    });
}

/// `rows`, a label and a value each, the values in a column of their own.
fn listed(ui: &mut Ui, p: &Palette, rows: &[(Name, String)]) {
    let font = TextStyle::Body.resolve(ui.style());
    let widths = rows
        .iter()
        .map(|(label, _)| text_width(ui, label.said(), &font));
    let widest = widths.fold(0.0, f32::max).ceil();
    let first = widest.min(LABELS * ui.available_width());
    let down = Layout::top_down(Align::Min);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(ACROSS, DOWN);
        ui.spacing_mut().interact_size.y = 0.0;
        for (label, value) in rows {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(first, 0.0), down, |ui| {
                    ui.set_width(first);
                    ui.add(Label::new(RichText::new(label.said()).weak()).wrap());
                });
                ui.add(Label::new(set(label, value, p)).wrap());
            });
        }
    });
}

/// A row's value: figures alone are in the figures font, the id small in it, as it is long.
fn set(label: &Name, value: &str, p: &Palette) -> WidgetText {
    if *label == Name::Ours(ID) {
        let small = FontId::new(10.5, p.figures.family.clone());
        let mut job = LayoutJob::simple(value.into(), small, p.ink_2, 0.0);
        job.wrap.break_anywhere = true;
        job.sections[0].format.line_height = Some(16.0);
        return job.into();
    }
    let text = RichText::new(value);
    match matches!(label, Name::Ours(words) if FIGURES.contains(words)) {
        true => text.font(p.figures.clone()).into(),
        false => text.into(),
    }
}

/// The words of the decode record's line, the share it has decoded in the figures font, as the web
/// sets it in tabular figures.
fn figured(said: &str, ui: &Ui, p: &Palette) -> LayoutJob {
    let color = ui.visuals().weak_text_color();
    let body = TextStyle::Body.resolve(ui.style());
    let format = |font| TextFormat {
        valign: Align::Center,
        ..TextFormat::simple(font, color)
    };
    let mut job = LayoutJob::default();
    let share = said.find(" %").and_then(|at| {
        let from = said[..at]
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .len();
        (from < at).then_some((from, at + " %".len()))
    });
    match share {
        Some((from, to)) => {
            job.append(&said[..from], 0.0, format(body.clone()));
            job.append(&said[from..to], 0.0, format(p.figures.clone()));
            job.append(&said[to..], 0.0, format(body));
        }
        None => job.append(said, 0.0, format(body)),
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, FontSelection, RawInput, Theme};

    /// What `job` gives in a frame, as the fonts of its sections, for the text each is of.
    fn fonts(job: impl Fn(&Ui, &Palette) -> LayoutJob) -> (Palette, Vec<(String, FontId)>) {
        let ctx = Context::default();
        let palette = Palette::from_visuals(&ctx.style_of(Theme::Light).visuals);
        let mut sections = vec![];
        ctx.run_ui(RawInput::default(), |ui| {
            let job = job(ui, &palette);
            sections = (job.sections.iter())
                .map(|s| (s.byte_range.start.0..s.byte_range.end.0, &s.format.font_id))
                .map(|(range, font)| (job.text[range].to_owned(), font.clone()))
                .collect();
        })
        .drop_without_applying_deltas();
        (palette, sections)
    }

    /// The figures of a recording are set in the figures font, their words in the body's.
    #[test]
    fn figures_alone_are_in_figures() {
        let in_figures = |label: Marked| {
            let (palette, sections) = fonts(|ui, p| {
                let set = set(&Name::Ours(label), "1\u{a0}ns", p);
                let job = set.into_layout_job(ui.style(), FontSelection::Default, Align::LEFT);
                (*job).clone()
            });
            sections[0].1.family == palette.figures.family
        };
        for label in [
            tr_mark!("Length"),
            tr_mark!("One tick"),
            tr_mark!("Size"),
            tr_mark!("Content id"),
        ] {
            assert!(in_figures(label), "{label:?}");
        }
        for label in [
            tr_mark!("Recording"),
            tr_mark!("Channels"),
            tr_mark!("From"),
            tr_mark!("Converted by"),
        ] {
            assert!(!in_figures(label), "{label:?}");
        }
    }

    /// The share decoded is set in the figures font, and the rest of the line in words.
    #[test]
    fn the_share_decoded_is_in_figures() {
        let said = "Decoding from the start, 37 %, as the recording has no decode record";
        let (palette, sections) = fonts(|ui, p| figured(said, ui, p));
        let sections: Vec<_> = (sections.iter())
            .map(|(text, font)| (&text[..], *font == palette.figures))
            .collect();
        assert_eq!(
            sections,
            [
                ("Decoding from the start, ", false),
                ("37 %", true),
                (", as the recording has no decode record", false),
            ]
        );
    }
}
