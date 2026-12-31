//! A recording's address and, optionally, its sidecar's, as the reader types them: in a tab with
//! nothing open, and in Open an address…'s form over what is open.

use eframe::egui::{self, Align2, Context, Response, TextEdit, Ui, Vec2, vec2};
use escapement_tickwave_egui::{Palette, modal};
use escapement_tickwave_words::{of, tr, tr_mark};

use crate::command::Next;
use crate::http::is_address;
use crate::keys::{self, VIEWS};
use crate::lines;

/// How wide the form is, which has room beside its names for a long address.
const WIDTH: f32 = 640.0;
/// What Open says to a field that holds no address.
pub const NOT_AN_ADDRESS: &str = tr_mark!("Give an address starting http:// or https://.");
pub const SIDECARS: &str = tr_mark!("Its sidecar's address, if it has one");

#[derive(Default)]
pub struct Addresses {
    pub recording: String,
    pub sidecar: String,
}

impl Addresses {
    /// What opens them, or why they can't be.
    pub fn next(&self) -> Result<Next, &'static str> {
        let recording = self.recording.trim().to_owned();
        let sidecar = Some(self.sidecar.trim().to_owned()).filter(|s| !s.is_empty());
        let given = || std::iter::once(&recording).chain(&sidecar);
        match given().all(|given| is_address(given)) {
            true => Ok(Next::Address { recording, sidecar }),
            false => Err(NOT_AN_ADDRESS),
        }
    }

    /// The fields, each `size` large, and whether Enter ended the typing there.
    pub fn recording_field(&mut self, ui: &mut Ui, size: Vec2) -> (Response, bool) {
        let hint = "https://example.org/capture.tickwave";
        field(ui, (&mut self.recording, hint), size)
    }

    pub fn sidecar_field(&mut self, ui: &mut Ui, size: Vec2) -> (Response, bool) {
        let hint = "https://example.org/capture.annotations.toml";
        field(ui, (&mut self.sidecar, hint), size)
    }
}

fn field(ui: &mut Ui, (text, hint): (&mut String, &str), size: Vec2) -> (Response, bool) {
    let edit = TextEdit::singleline(text)
        .hint_text(hint)
        .align(Align2::LEFT_CENTER);
    let edit = ui.add_sized(size, edit);
    let entered = edit.lost_focus() && VIEWS.pressed(ui.ctx(), keys::FORM, egui::Key::Enter);
    (edit, entered)
}

/// Open an address…'s form.
#[derive(Default)]
pub struct AddressForm {
    pub given: Addresses,
    /// Why the last Open was refused.
    pub problem: Option<&'static str>,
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
            modal::title(ui, palette, tr!("Open an address"));
            let names = [tr!("The recording's address"), of(SIDECARS)];
            let rows = modal::Rows::new(ui, names);
            let given = &mut self.given;
            let size = |ui: &Ui| vec2(ui.available_width(), ui.spacing().interact_size.y);
            let (recording, first) = rows.row(ui, names[0], |ui, said| {
                let (field, entered) = given.recording_field(ui, size(ui));
                (field.labelled_by(said.id), entered)
            });
            let second = rows.row(ui, names[1], |ui, said| {
                let (field, entered) = given.sidecar_field(ui, size(ui));
                field.labelled_by(said.id);
                entered
            });
            if !std::mem::replace(&mut self.focused, true) {
                recording.request_focus();
            }
            open = first || second;
            if let Some(problem) = self.problem {
                let text = egui::RichText::new(of(problem)).color(ui.visuals().error_fg_color);
                let said = ui.label(text);
                lines::live(ui, said.id);
            }
            modal::buttons(ui, &[tr!("Cancel"), tr!("Open")], |ui| {
                cancel = ui.button(tr!("Cancel")).clicked();
                let given = !self.given.recording.trim().is_empty();
                open |= modal::primary(ui, palette, given, tr!("Open")).clicked();
            });
        });
        if cancel || (modal.should_close() && !open) {
            return Some(Answer::Cancelled);
        }
        if !open {
            return None;
        }
        match self.given.next() {
            Ok(next) => Some(Answer::Open(next)),
            Err(why) => {
                self.problem = Some(why);
                None
            }
        }
    }
}
