//! The form for a channel worked out from a capture's others: a sensor's reading, power, or a
//! difference, as the Open page's form asks for one (escapement-tickwave-import's `derive`, which says
//! whether the figures make one).

use eframe::egui;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::sheet::{Sheet, Stands};
use escapement_tickwave_import::derive::{Derive, Rule};

use crate::keys::{self, VIEWS};
use crate::lines::{named, text_width};
use crate::look;

/// A channel to work from.
pub struct Choice {
    /// Its row's.
    pub key: String,
    /// The name typed for it.
    pub name: String,
    /// It is a sensor's reading added here, which only power takes.
    pub added: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum What {
    #[default]
    Sensor,
    Power,
    Difference,
}

impl What {
    const ALL: [Self; 3] = [Self::Sensor, Self::Power, Self::Difference];

    fn words(self) -> &'static str {
        match self {
            Self::Sensor => "A sensor's reading",
            Self::Power => "Power",
            Self::Difference => "A difference",
        }
    }
}

#[derive(Default)]
pub struct Form {
    open: bool,
    what: What,
    /// The channels chosen, by their keys; the first there are where these aren't.
    from: [String; 2],
    output: String,
    reading: String,
    zero: String,
    name: String,
    /// Its output takes the focus as the form is next drawn.
    fresh: bool,
    /// Why the last Add added nothing.
    pub problem: Option<String>,
}

/// A field for a figure, and the name's.
const FIGURE_WIDTH: f32 = 88.0;
const NAME_WIDTH: f32 = 96.0;
const TITLE: &str = "A channel worked out from others";

impl Form {
    pub fn open(&mut self) {
        self.open = true;
        self.fresh = true;
        self.problem = None;
    }

    /// Opens it for a sensor's reading from the channel `key`.
    pub fn sensor(&mut self, key: String) {
        self.open();
        self.what = What::Sensor;
        self.from[0] = key;
    }

    /// The form while it is open, in a sheet that `by` drops down, `idle` where it takes one. What Add
    /// asked for, each channel by its key.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        by: &egui::Response,
        (choices, idle): (&[Choice], bool),
    ) -> Option<Derive> {
        let mut open = self.open;
        let sheet = Sheet::new(
            egui::Id::unique("a channel to add"),
            by,
            look::titled(TITLE),
        );
        let sheet = sheet.stands(by.rect, Stands::Under);
        let asked = sheet.show(ctx, p, &mut open, |ui| {
            ui.add_enabled_ui(idle, |ui| self.fields(ui, choices, look::TALL))
                .inner
        });
        self.open = open;
        asked.flatten()
    }

    /// Its fields, `height` tall, and what Add asked for.
    fn fields(&mut self, ui: &mut egui::Ui, choices: &[Choice], height: f32) -> Option<Derive> {
        let offered: Vec<&Choice> = (choices.iter())
            .filter(|c| self.what == What::Power || !c.added)
            .collect();
        self.settle(&offered);
        let was = self.what;
        let mut add = false;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(height);
            ui.label("What");
            let what = egui::ComboBox::from_id_salt("derive what")
                .selected_text(self.what.words())
                .show_ui(ui, |ui| {
                    for what in What::ALL {
                        ui.selectable_value(&mut self.what, what, what.words());
                    }
                });
            named(ui, &what.response, "What");
            let words = match self.what {
                What::Sensor => ["From", ""],
                What::Power => ["Voltage", "Current"],
                What::Difference => ["From", "less"],
            };
            for (i, words) in words.into_iter().enumerate().filter(|(_, w)| !w.is_empty()) {
                ui.label(words);
                channel(ui, i, words, &offered, &mut self.from[i]);
            }
            let mut field = |ui: &mut egui::Ui, text: &mut String, width, label, hint: &str| {
                let edit = egui::TextEdit::singleline(text).hint_text(hint);
                let edit = ui.add_sized([width, height], edit);
                named(ui, &edit, label);
                if edit.lost_focus() {
                    add |= VIEWS.pressed(ui.ctx(), keys::FORM, egui::Key::Enter);
                }
                edit
            };
            if self.what == What::Sensor {
                ui.label("Its output");
                let output = field(ui, &mut self.output, FIGURE_WIDTH, "Its output", "100 mV");
                if std::mem::take(&mut self.fresh) {
                    output.request_focus();
                    output.scroll_to_me(None);
                }
                ui.label("is a reading of");
                field(ui, &mut self.reading, FIGURE_WIDTH, "a reading of", "1 mA");
                ui.label("Output at 0");
                field(ui, &mut self.zero, FIGURE_WIDTH, "Output at 0", "0 V");
            }
            ui.label("Name");
            field(ui, &mut self.name, NAME_WIDTH, "Name", "");
            add |= ui.button("Add").clicked();
        });
        if self.what != was {
            self.problem = None;
        }
        if let Some(problem) = &self.problem {
            let color = ui.visuals().error_fg_color;
            let said = ui.add(egui::Label::new(egui::RichText::new(problem).color(color)).wrap());
            crate::lines::live(ui, said.id);
        }
        add.then(|| self.asked()).flatten()
    }

    /// Two channels to choose are two, where there are, and each is one there is.
    fn settle(&mut self, offered: &[&Choice]) {
        let is = |key: &String| offered.iter().any(|c| c.key == *key);
        let first = |but: Option<&String>| {
            let other = offered.iter().find(|c| Some(&c.key) != but);
            (other.or(offered.first())).map_or_else(String::new, |c| c.key.clone())
        };
        if !is(&self.from[0]) {
            self.from[0] = first(None);
        }
        if !is(&self.from[1]) {
            self.from[1] = first(Some(&self.from[0]));
        }
    }

    fn asked(&mut self) -> Option<Derive> {
        let name = self.name.trim().to_owned();
        if name.is_empty() {
            self.problem = Some("Give it a name.".into());
            return None;
        }
        let from = self.from.clone();
        let rule = match self.what {
            What::Sensor => Rule::Sensor {
                from: from[0].clone(),
                output: self.output.clone(),
                reading: self.reading.clone(),
                zero: Some(self.zero.trim().to_owned()).filter(|z| !z.is_empty()),
            },
            What::Power => Rule::Power { from },
            What::Difference => Rule::Difference { from },
        };
        Some(Derive { name, rule })
    }
}

/// The dropdown for the form's channel `i`, named `label`, as wide as the widest name.
fn channel(ui: &mut egui::Ui, i: usize, label: &str, offered: &[&Choice], key: &mut String) {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let widest = (offered.iter())
        .map(|c| text_width(ui, &c.name, &font))
        .fold(0.0, f32::max);
    let shown = (offered.iter().find(|c| c.key == *key)).map_or("", |c| c.name.as_str());
    let menu = egui::ComboBox::from_id_salt(("derive from", i))
        .width(widest + ui.spacing().icon_width + 2.0 * ui.spacing().button_padding.x)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for c in offered {
                ui.selectable_value(key, c.key.clone(), &c.name);
            }
        });
    named(ui, &menu.response, label);
}
