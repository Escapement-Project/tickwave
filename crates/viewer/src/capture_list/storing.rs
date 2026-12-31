//! How the recording that Save makes of a capture is stored: its title, its sample rate where the
//! capture says none, its encoding and its metadata. They stand in the sheet its name drops down.

use eframe::egui::{CollapsingHeader, DragValue, Key, Label, Response, TextEdit, Ui};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::{LEVELS, MOST_BLOCK_KIB, Shaping, Storing};
use crate::capture_words::meta_of;
use crate::keys::{self, VIEWS};
use crate::lines::named;
use crate::look;

const RATE: Marked = tr_mark!("Sample rate");
/// Why it is asked for, and what it takes.
pub const RATE_MISSING: Marked =
    tr_mark!("This export doesn't record its digital channels' sample rate.");
const RATE_TAKES: Marked = tr_mark!(
    "Leave it empty to infer it from the edges, or give the rate the capture ran at, such as 50M."
);
const TITLE: Marked = tr_mark!("Title");
const LEVEL: Marked = tr_mark!("zstd level");
const BLOCK: Marked = tr_mark!("Block size, in KiB");
const META: Marked = tr_mark!("Metadata, one key = value a line");

impl Shaping {
    /// Whether the reader is to be put in one of the fields.
    pub fn stores(&self) -> bool {
        self.storing.is_some()
    }

    /// Says why Save can't write it, and puts the reader at the metadata where that is why.
    pub fn cannot_save(&mut self, why: String) {
        if meta_of(&self.rest.meta).as_ref() == Err(&why) {
            self.storing = Some(Storing::Meta);
        }
        self.problem = Some(why);
    }

    /// Lays the fields out.
    pub fn storing(&mut self, ui: &mut Ui) {
        let to = self.storing.take();
        ui.spacing_mut().item_spacing.y = look::FIELDS_APART;
        one_line(ui, of(TITLE), TextEdit::singleline(&mut self.rest.title));
        if self.rate_missing {
            let edit = TextEdit::singleline(&mut self.rate).hint_text(tr!("from the edges"));
            let rate = one_line(ui, of(RATE), edit);
            put_in(&rate, to == Some(Storing::Rate));
            let how = look::quiet(ui, format!("{} {}", of(RATE_MISSING), of(RATE_TAKES)));
            ui.add(Label::new(how).wrap());
        }
        let encoding = CollapsingHeader::new(tr!("Encoding")).id_salt("how it's stored");
        let open = (to == Some(Storing::Meta)).then_some(true);
        encoding.open(open).show_unindented(ui, |ui| {
            let level = DragValue::new(&mut self.rest.level).range(LEVELS);
            look::field(ui, of(LEVEL), level);
            let block = DragValue::new(&mut self.rest.block_kib).range(1..=MOST_BLOCK_KIB);
            look::field(ui, of(BLOCK), block);
            ui.label(of(META));
            let meta = TextEdit::multiline(&mut self.rest.meta).hint_text("firmware = verge");
            let meta = ui.add(meta.desired_rows(3).desired_width(f32::INFINITY));
            named(ui, &meta, of(META));
            put_in(&meta, to == Some(Storing::Meta));
        });
    }
}

fn one_line(ui: &mut Ui, words: &str, edit: TextEdit<'_>) -> Response {
    let edit = look::field(ui, words, edit);
    // What is typed is taken as it is, so Enter has nothing more to do.
    if edit.lost_focus() && VIEWS.pressed(ui.ctx(), keys::FORM, Key::Enter) {
        edit.request_focus();
    }
    edit
}

fn put_in(field: &Response, there: bool) {
    if there {
        field.request_focus();
        field.scroll_to_me(None);
    }
}
