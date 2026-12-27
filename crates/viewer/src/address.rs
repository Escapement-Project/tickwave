//! Open an address…'s form: the recording's address and, optionally, its sidecar's, as the Open
//! page's form takes them.

use eframe::egui::{self, Context, Ui};
use escapement_tickwave_egui::{Palette, modal};

use crate::command::Next;
use crate::http::is_address;
use crate::keys::{self, VIEWS};
use crate::lines;

/// How wide the form is, which has room beside its names for a long address.
const WIDTH: f32 = 640.0;
/// What Open says to a field that holds no address.
pub const NOT_AN_ADDRESS: &str = "Give an address starting http:// or https://.";

#[derive(Default)]
pub struct AddressForm {
    pub recording: String,
    pub sidecar: String,
    /// Why the last Open was refused.
    pub problem: Option<String>,
    /// The form's first frame has put the keyboard in the recording's field.
    pub focused: bool,
}

/// How the form was put away.
pub enum Answer {
    Open(Next),
    Cancelled,
}

impl AddressForm {
    /// The form over the window. Open, or Enter in a field, hands the addresses on where each is
    /// one; Cancel, Escape or a click off it puts it away.
    pub fn show(&mut self, ctx: &Context, palette: &Palette) -> Option<Answer> {
        let mut open = false;
        let mut cancel = false;
        let id = egui::Id::unique("open an address");
        let modal = modal::show(ctx, palette, id, WIDTH, |ui| {
            modal::title(ui, palette, "Open an address");
            let names = [
                "The recording's address",
                "Its sidecar's address, if it has one",
            ];
            let rows = modal::Rows::new(ui, names);
            let field = |ui: &mut Ui, name: &str, text: &mut String, hint: &str| {
                rows.row(ui, name, |ui, said| {
                    let edit = ui.add(
                        egui::TextEdit::singleline(text)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY),
                    );
                    let edit = edit.labelled_by(said.id);
                    let entered =
                        edit.lost_focus() && VIEWS.pressed(ui.ctx(), keys::FORM, egui::Key::Enter);
                    (edit, entered)
                })
            };
            let (first_field, first) = field(
                ui,
                names[0],
                &mut self.recording,
                "https://example.org/capture.tickwave",
            );
            let (_, second) = field(
                ui,
                names[1],
                &mut self.sidecar,
                "https://example.org/capture.annotations.toml",
            );
            if !self.focused {
                first_field.request_focus();
                self.focused = true;
            }
            open = first || second;
            if let Some(problem) = &self.problem {
                let text = egui::RichText::new(problem).color(ui.visuals().error_fg_color);
                let said = ui.label(text);
                lines::live(ui, said.id);
            }
            modal::buttons(ui, &["Cancel", "Open"], |ui| {
                cancel = ui.button("Cancel").clicked();
                let given = !self.recording.trim().is_empty();
                open |= modal::primary(ui, palette, given, "Open").clicked();
            });
        });
        if cancel || (modal.should_close() && !open) {
            return Some(Answer::Cancelled);
        }
        if !open {
            return None;
        }
        let recording = self.recording.trim().to_owned();
        let sidecar = Some(self.sidecar.trim().to_owned()).filter(|s| !s.is_empty());
        if ![&recording]
            .into_iter()
            .chain(&sidecar)
            .all(|a| is_address(a))
        {
            self.problem = Some(NOT_AN_ADDRESS.into());
            return None;
        }
        Some(Answer::Open(Next::Address { recording, sidecar }))
    }
}
