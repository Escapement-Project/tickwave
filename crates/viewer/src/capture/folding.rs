//! The persistence views a capture's sidecar declares, its `[[persistence]]` tables: the one shown in
//! the graph's place, the picker, and the marks of its fold.

use eframe::egui;
use escapement_tickwave_egui::view::ChannelInfo;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::persistence::readout_words;
use escapement_tickwave_egui::{Folded, Viewer};

use crate::lines::{Line, figures, words};

/// The picker's words while no persistence view shows, and its first item's.
pub(super) const PERSISTENCE: &str = "Persistence";
pub(super) const NO_TABLE: &str = "None";
/// What the picker is, as a screen reader names it: the web's label for its select.
pub(super) const PICKER_NAME: &str = "Persistence view";
/// The most the picker takes across, for a table whose label is long.
const PICKER_MOST: f32 = 240.0;

/// A persistence view's marks as the readout gives them, from the anchor in `readout_words`'
/// words: its cursor line's figures, each with its name, and its cursor and selection lines.
pub(super) struct ViewMarks {
    pub(super) slots: Vec<(&'static str, String)>,
    pub(super) cursor: Option<Line>,
    pub(super) span: Option<Line>,
}

/// The persistence views declared, and the one shown.
#[derive(Default)]
pub(super) struct Folding {
    /// The persistence views the sidecar declares, each its id and label, in file order: read as
    /// the capture opens and each time the viewer takes another sidecar.
    pub(super) tables: Vec<(String, String)>,
    /// The persistence view shown in the graph's place, by its id.
    pub(super) persistence: Option<String>,
    /// Why the persistence view asked for doesn't show: the sidecar has no such table.
    pub(super) problem: Option<String>,
    /// What the persistence view drew last: its marks, for the readout.
    pub(super) folded: Option<Folded>,
}

impl Folding {
    /// The persistence views the sidecar the viewer reads declares, read again: where the one
    /// shown is gone, the rows show again and the toolbar's line says why.
    pub(super) fn read_tables(&mut self, viewer: &Viewer, channels: &[ChannelInfo]) {
        let label = |t: &escapement_tickwave_egui::view::persistence::Persistence| {
            // As the web's `tableLabel`: its own, else every trace's channel joined.
            t.label().map(str::to_owned).unwrap_or_else(|| {
                (t.traces().iter())
                    .filter_map(|tr| channels.get(tr.channel()).map(|c| c.name.as_str()))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
        };
        let read = viewer.recording(|r| r.persistences());
        self.tables = (read.unwrap_or_default().iter())
            .map(|t| (t.id().to_owned(), label(t)))
            .collect();
        self.show_table(self.persistence.clone());
    }

    /// Shows the persistence view `id` in the graph's place, or the rows with None; one the
    /// sidecar doesn't declare shows the rows, and the toolbar's line says so.
    pub(super) fn show_table(&mut self, id: Option<String>) {
        self.problem = None;
        self.persistence = match id {
            Some(id) if !self.tables.iter().any(|(t, _)| *t == id) => {
                self.problem = Some(format!(
                    "Persistence: the sidecar has no [[persistence]] table {id:?}"
                ));
                None
            }
            id => id,
        };
        if self.persistence.is_none() {
            self.folded = None;
        }
    }

    /// The persistence view's picker, the toolbar's last control, where the sidecar declares any:
    /// "Persistence" while the rows show, else the table's label; None and each table's label in
    /// its list. As wide as the widest of its words, at most `PICKER_MOST`, so it holds its place
    /// as the choice changes. Named "Persistence view", the web's label, its value the words it
    /// shows; it draws no label of its own.
    pub(super) fn picker(&mut self, ui: &mut egui::Ui) {
        if self.tables.is_empty() {
            return;
        }
        ui.separator();
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width = |text: &str| {
            let galley =
                ui.painter()
                    .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE);
            galley.size().x
        };
        let widest = (self.tables.iter())
            .map(|(_, label)| width(label))
            .fold(width(PERSISTENCE).max(width(NO_TABLE)), f32::max);
        let shown = (self.persistence.as_ref())
            .and_then(|id| self.tables.iter().find(|(t, _)| t == id))
            .map_or(PERSISTENCE, |(_, label)| label.as_str())
            .to_owned();
        let mut chosen = self.persistence.clone();
        let value = shown.clone();
        // Its button's words, then a gap and the icon, padded either side.
        let sp = ui.spacing();
        let icon = sp.item_spacing.x + sp.icon_spacing + sp.icon_width + 2.0 * sp.button_padding.x;
        let picked = egui::ComboBox::from_id_salt("persistence")
            .selected_text(shown)
            .width((widest + icon).min(PICKER_MOST))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, None, NO_TABLE);
                for (id, label) in &self.tables {
                    ui.selectable_value(&mut chosen, Some(id.clone()), label);
                }
            });
        let enabled = ui.is_enabled();
        picked.response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, PICKER_NAME);
            info.current_text_value = Some(value.clone());
            info
        });
        if chosen != self.persistence {
            self.show_table(chosen);
        }
    }

    /// The persistence view's marks as the readout gives them; None while the rows show.
    pub(super) fn view_marks(&self, timebase: Ratio, cursor_step: Ratio) -> Option<ViewMarks> {
        self.persistence.as_ref()?;
        let f = self.folded.as_ref();
        let [a, b] = f.map_or([None, None], |f| f.cursors);
        let selection = f
            .and_then(|f| f.selection.as_ref())
            .map(|s| (s.start, s.end));
        let mut lines = readout_words(a, b, selection, timebase, cursor_step).into_iter();
        let line = |l: &[(&str, String)]| {
            Line(
                l.iter()
                    .flat_map(|(name, value)| [words(*name), figures(value.clone())])
                    .collect(),
            )
        };
        let slots = a.and_then(|_| lines.next()).unwrap_or_default();
        let span = selection.and_then(|_| lines.next()).map(|l| line(&l));
        Some(ViewMarks {
            cursor: a.map(|_| line(&slots)),
            span,
            slots,
        })
    }
}
