//! The sheet beside `+ Row` for a channel worked out from others: a current from the voltage over a
//! shunt, a power, or a difference. What it comes to over the whole of the recording is drawn before it
//! is added. For a digital channel it takes only the one that is made from, whose levels are set on its
//! trace.

mod drawings;
mod trial;

use eframe::egui::{
    Align, Align2, Button, ComboBox, Context, CornerRadius, FontFamily, FontId, Id, Label, Layout,
    Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, UiBuilder,
    WidgetInfo, pos2, vec2,
};
use egui::class::HasClasses as _;
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::modal::PRIMARY;
use escapement_tickwave_egui::sheet::{Sheet, Stands};
use escapement_tickwave_egui::{Palette, Pictures, Viewer};
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_present::worked::{Choice, Make, inputs, product};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use crate::keys::{self, VIEWS};
use crate::lines::{live, named, text_width};
use crate::links::link;
use crate::look;
use trial::Trial;
pub use trial::Work;

const TITLE: Marked = tr_mark!("Worked out from others");
const WIDE: f32 = 400.0;
/// One of what can be worked out, and between two of them.
const TILE: f32 = 74.0;
const TILES_APART: f32 = 6.0;
const ROUND: f32 = 6.0;
/// A channel to work from: its word, its field, and its trace, in a window as narrow as `NARROW` too.
const INPUT: f32 = 30.0;
const INPUTS_APART: f32 = 8.0;
const WORD: f32 = 62.0;
const ACROSS: f32 = 10.0;
const TRACE: f32 = 150.0;
const TRACE_NARROW: f32 = 110.0;
const TRACE_TALL: f32 = 28.0;
const NARROW: f32 = 640.0;
/// Between a field and the words over it, and between two fields.
const UNDER: f32 = 3.0;
const FIELDS_APART: f32 = 8.0;
/// What it comes to, and its greatest value over its least.
const RESULT: f32 = 62.0;
const REACH: f32 = 88.0;
const APART: f32 = 12.0;

const BY_OUTPUT: Marked = tr_mark!("By what its output stands for");
const BY_SHUNT: Marked = tr_mark!("By a shunt and its gain");
const FIRST: Marked = tr_mark!("Work one out first");
const ADD: Marked = tr_mark!("Add the row");
const DIGITAL: Marked = tr_mark!("Digital");
const SET_LEVELS: Marked = tr_mark!("Set its levels");

/// What the reader types in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Shunt,
    Gain,
    Zero,
    Output,
    Reading,
    AtZero,
    Name,
}

/// What a field says while it is empty.
#[derive(Clone, Copy)]
enum Hint {
    Words(Marked),
    Figure(&'static str),
}

/// The fields for a current, by a shunt and by what the sensor's output stands for: the words over each
/// and what it says while it is empty, which is what it counts as then, or an example of what to type.
const SHUNT: [(Field, Marked, Hint); 3] = [
    (
        Field::Shunt,
        tr_mark!("Shunt, Ω"),
        Hint::Words(tr_mark!("such as 0.5")),
    ),
    (Field::Gain, tr_mark!("Gain"), Hint::Figure("1")),
    (
        Field::Zero,
        tr_mark!("At no current, mV"),
        Hint::Figure("0"),
    ),
];
const OUTPUT: [(Field, Marked, Hint); 3] = [
    (
        Field::Output,
        tr_mark!("Its output"),
        Hint::Words(tr_mark!("such as 100 mV")),
    ),
    (
        Field::Reading,
        tr_mark!("is a reading of"),
        Hint::Words(tr_mark!("such as 1 mA")),
    ),
    (Field::AtZero, tr_mark!("Output at 0"), Hint::Figure("0 V")),
];

/// Where the focus goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    /// The channel at this input.
    Input(usize),
    Field(Field),
}

/// Why the fields don't say what to work out yet, and what would.
struct Missing {
    why: String,
    at: At,
}

/// What there is to work from.
pub struct With<'a> {
    pub choices: &'a [Choice],
    /// What a digital channel can be made from.
    pub analogs: &'a [Choice],
    /// The names there are, which no other channel can have.
    pub names: &'a [String],
    pub viewer: &'a Viewer,
    /// A choice's channel in `viewer`, by its key.
    pub channel: &'a dyn Fn(&str) -> Option<usize>,
    /// Whether one can be added now.
    pub idle: bool,
}

/// What the reader asks for, with each channel by its key.
pub enum Asked {
    Add(Derive),
    /// The levels of a digital channel from this one.
    Levels(String),
}

/// The sheet and what is typed in it, which stays as it shuts until a channel is added.
#[derive(Default)]
pub struct WorkedOut {
    open: bool,
    /// What is typed is of a channel that is being added, for whose row the sheet waits.
    adding: bool,
    make: Make,
    /// It is for a digital channel, not for what `make` says.
    digital: bool,
    /// The sensor goes by what its output stands for, not by a shunt and its amplifier.
    by_output: bool,
    /// The channel at each input, by its key.
    from: [String; 2],
    typed: [String; 7],
    /// What takes the focus as it is next drawn.
    next: Option<At>,
    /// Why the last Add added nothing.
    problem: Option<String>,
    trial: Trial,
    traces: Pictures,
}

impl WorkedOut {
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Shuts it, where it is open: whether it was.
    pub fn shut(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }

    /// Opens it for a current from the channel `key`.
    pub fn current_from(&mut self, key: String) {
        self.to(Make::Current);
        self.from[0] = key;
        self.next = Some(self.first_field());
        self.open();
    }

    /// The last channel asked for is being added.
    pub fn adds(&mut self) {
        self.adding = true;
    }

    /// Nothing is being added: what was may have been cancelled.
    pub fn rests(&mut self) {
        self.adding = false;
    }

    /// What was being added couldn't be, and why. Whether the sheet is open, and says so.
    pub fn failed(&mut self, why: &str) -> bool {
        let says = std::mem::take(&mut self.adding) && self.open;
        if says {
            self.refused(why.to_owned());
        }
        says
    }

    /// The sheet of the capture that takes this one's place: as it stands, but shut and without what is
    /// typed where the channel was added.
    pub fn carried(&mut self) -> Self {
        let mut was = std::mem::take(self);
        if was.adding {
            (was.open, was.typed) = Default::default();
        }
        Self {
            open: was.open,
            make: was.make,
            digital: was.digital,
            by_output: was.by_output,
            from: was.from,
            typed: was.typed,
            ..Self::default()
        }
    }

    /// The last channel asked for can't be, and why.
    pub fn refused(&mut self, why: String) {
        self.problem = Some(why);
    }

    /// Shows it while it is open, beside `by`: `tries` gives the work that makes a small recording of a
    /// channel, or why it can't be worked out.
    pub fn show(
        &mut self,
        ctx: &Context,
        p: &Palette,
        by: &Response,
        with: &With<'_>,
        tries: impl FnOnce(&Derive) -> Result<Work, String>,
    ) -> Option<Asked> {
        let mut open = self.open;
        let sheet = Sheet::new(
            Id::unique("worked out from others"),
            by,
            look::titled(of(TITLE)),
        );
        let sheet = sheet.stands(by.rect, Stands::Beside).wide(WIDE);
        let asked = sheet.show(ctx, p, &mut open, |ui| {
            ui.add_enabled_ui(with.idle, |ui| self.parts(ui, p, with, tries))
                .inner
        });
        let asked = asked.flatten();
        self.open = open && !matches!(asked, Some(Asked::Levels(_)));
        if !self.open {
            (self.trial, self.traces) = Default::default();
            (self.problem, self.next) = Default::default();
        }
        asked
    }

    fn parts(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        with: &With<'_>,
        tries: impl FnOnce(&Derive) -> Result<Work, String>,
    ) -> Option<Asked> {
        // Which needs no unit.
        self.digital |= with.choices.is_empty();
        let was = self.stands();
        if self.makes(ui, p) {
            if let [only] = with.analogs {
                return Some(Asked::Levels(only.key.clone()));
            }
            self.digital = true;
        }
        self.inputs(ui, p, with);
        if self.digital {
            (self.trial, self.problem) = Default::default();
            let set = set_levels(ui) && !self.from[0].is_empty();
            return set.then(|| Asked::Levels(self.from[0].clone()));
        }
        let mut add = false;
        if self.make == Make::Current {
            add |= self.circuit(ui, p);
        }
        let free = self.make.name(with.names.iter().map(String::as_str));
        let why = self.problem.as_ref().or(self.trial.refused.as_ref());
        let room = result_room(ui, p, why.map(String::as_str));
        add |= self.end(ui, &free);

        if self.stands() != was {
            self.problem = None;
        }
        let asked = self.asked(with, free);
        self.trial.ask(ui.ctx(), asked.as_ref().ok(), tries);
        if let Some(room) = room {
            self.trial.draw(ui, p, room);
        }
        if !add {
            return None;
        }
        match asked {
            Ok(asked) => Some(Asked::Add(asked)),
            Err(missing) => {
                self.problem = Some(missing.why);
                self.next = Some(missing.at);
                ui.ctx().request_repaint();
                None
            }
        }
    }

    /// All that the reader sets in it.
    fn stands(&self) -> (Make, bool, [String; 2], [String; 7]) {
        let (from, typed) = (self.from.clone(), self.typed.clone());
        (self.make, self.by_output, from, typed)
    }

    fn to(&mut self, make: Make) {
        self.digital = false;
        if make != self.make {
            (self.make, self.from) = (make, Default::default());
        }
    }

    fn first_field(&self) -> At {
        At::Field(match self.by_output {
            true => Field::Output,
            false => Field::Shunt,
        })
    }

    fn text(&self, field: Field) -> &str {
        self.typed[field as usize].trim()
    }

    /// Gives `r` the focus where that is for `at`.
    fn focus(&mut self, at: At, r: &Response) {
        if self.next.take_if(|next| *next == at).is_some() {
            r.request_focus();
            r.scroll_to_me(None);
        }
    }

    /// What can be worked out, each under its drawing. Whether the one for a digital channel was
    /// pressed.
    fn makes(&mut self, ui: &mut Ui, p: &Palette) -> bool {
        let wide = (ui.available_width() - 3.0 * TILES_APART) / 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = TILES_APART;
            for make in Make::ALL {
                let words = match make {
                    Make::Current => tr_mark!("Current"),
                    Make::Power => tr_mark!("Power"),
                    Make::Difference => tr_mark!("Difference"),
                };
                let on = !self.digital && make == self.make;
                let draw = |ui: &Ui, at| drawings::make(ui, p, make, at);
                if tile(ui, p, (of(words), on), wide, draw).clicked() {
                    self.to(make);
                }
            }
            let draw = |ui: &Ui, at| drawings::digital(ui, p, at);
            tile(ui, p, (of(DIGITAL), self.digital), wide, draw).clicked()
        })
        .inner
    }

    /// The channels it is worked out from, each beside its trace over the whole of the recording.
    fn inputs(&mut self, ui: &mut Ui, p: &Palette, with: &With<'_>) {
        let wants = match self.digital {
            true => vec![(tr!("From"), with.analogs.iter().collect())],
            false => inputs(self.make, with.choices),
        };
        self.settle(&wants);
        let length = with.viewer.recording(|r| r.length());
        let font = FontId::new(TextStyle::Body.resolve(ui.style()).size, strong());
        let words = (wants.iter()).map(|(word, _)| text_width(ui, word, &font));
        let words = words.fold(WORD, f32::max);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = INPUTS_APART;
            for (i, (word, among)) in wants.iter().enumerate() {
                let size = vec2(ui.available_width(), INPUT);
                let (at, _) = ui.allocate_exact_size(size, Sense::hover());
                let (left, font) = (at.left_center(), font.clone());
                ui.painter()
                    .text(left, Align2::LEFT_CENTER, word, font, p.ink);
                let field = at.with_min_x(at.left() + words + ACROSS);
                let middle = Layout::left_to_right(Align::Center);
                let ui = &mut ui.new_child(UiBuilder::new().max_rect(field).layout(middle));
                ui.spacing_mut().interact_size.y = INPUT;
                // A power's second input is its current.
                if among.is_empty() && self.make == Make::Power && i == 1 {
                    let first = link(ui, p, of(FIRST));
                    self.focus(At::Input(i), &first);
                    if first.clicked() {
                        self.to(Make::Current);
                        self.next = Some(self.first_field());
                    }
                    continue;
                }
                let trace = match ui.ctx().content_rect().width() <= NARROW {
                    true => TRACE_NARROW,
                    false => TRACE,
                };
                let wide = field.width() - ACROSS - trace;
                let chooser = chooser(ui, (word, wide), among, &mut self.from[i]);
                self.focus(At::Input(i), &chooser);
                let trace = Rect::from_min_max(
                    pos2(at.right() - trace, at.center().y - TRACE_TALL / 2.0),
                    pos2(at.right(), at.center().y + TRACE_TALL / 2.0),
                );
                ui.painter().rect_filled(trace, UNDER, p.wash);
                if let Some(channel) = (with.channel)(&self.from[i]) {
                    let id = Id::unique(("worked out from", i));
                    let over = (channel, 0..length);
                    (self.traces).draw(ui, (id, trace), with.viewer, over, None, p);
                }
            }
        });
    }

    /// Has a channel at each input there is: the one chosen, else one that no input before it has, and
    /// by its name a sensor's for a sensor alone.
    fn settle(&mut self, wants: &[(&'static str, Vec<&Choice>)]) {
        let sensing = !self.digital && self.make == Make::Current;
        let sensor = |c: &Choice| {
            let name = c.shown.to_lowercase();
            name.contains("sens") || name.contains("shunt")
        };
        for (i, (_, among)) in wants.iter().enumerate() {
            let (before, from) = self.from.split_at_mut(i);
            let free = || among.iter().filter(|c| !before.contains(&c.key));
            let chosen = free().find(|c| c.key == from[0]);
            let likely = || free().find(|c| sensor(c) == sensing);
            let at = chosen.or_else(likely).or_else(|| free().next());
            from[0] = at
                .or(among.first())
                .map(|c| c.key.clone())
                .unwrap_or_default();
        }
    }

    /// A sensor's circuit over what is typed of it, and the way to its other one, which is as tall.
    /// Whether Enter was pressed in a field.
    fn circuit(&mut self, ui: &mut Ui, p: &Palette) -> bool {
        let mut entered = false;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let size = vec2(ui.available_width(), drawings::CIRCUIT.y);
            let (at, _) = ui.allocate_exact_size(size, Sense::hover());
            let fields = match self.by_output {
                true => {
                    drawings::output(ui, p, at);
                    OUTPUT
                }
                false => {
                    drawings::shunt(ui, p, at);
                    SHUNT
                }
            };
            let wide = (ui.available_width() - 2.0 * FIELDS_APART) / 3.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = FIELDS_APART;
                for (field, words, hint) in fields {
                    let hint = match hint {
                        Hint::Words(words) => of(words),
                        Hint::Figure(figure) => figure,
                    };
                    // While it is empty it says so in the words' own face, not as if it were filled in.
                    let figures = FontId::new(13.0, p.figures.family.clone());
                    let fonts = [figures, desktop::Role::Label.font()];
                    entered |= self.field(ui, (field, words, hint), (wide, fonts));
                }
            });
            let other = if self.by_output { BY_SHUNT } else { BY_OUTPUT };
            let other = RichText::new(of(other)).size(desktop::Role::Label.font().size);
            if link(ui, p, other).clicked() {
                self.by_output = !self.by_output;
                self.next = Some(self.first_field());
            }
        });
        entered
    }

    /// The field `of` under its words, `wide`, set in the first of `fonts` and while it is empty in the
    /// second. Whether Enter was pressed in it.
    fn field(
        &mut self,
        ui: &mut Ui,
        (field, words, hint): (Field, Marked, &str),
        (wide, [font, empty]): (f32, [FontId; 2]),
    ) -> bool {
        let edit = ui.vertical(|ui| {
            ui.set_width(wide);
            ui.spacing_mut().item_spacing.y = UNDER;
            ui.label(look::quiet(ui, of(words)));
            let hint = RichText::new(hint).font(empty);
            let edit = TextEdit::singleline(&mut self.typed[field as usize]).hint_text(hint);
            let edit = edit.font(font).align(Align2::LEFT_CENTER);
            ui.add_sized(vec2(wide, INPUT), edit)
        });
        let edit = edit.inner;
        named(ui, &edit, of(words));
        let entered =
            edit.lost_focus() && VIEWS.pressed(ui.ctx(), keys::FORM, eframe::egui::Key::Enter);
        self.focus(At::Field(field), &edit);
        entered
    }

    /// What it is to be called, `free` while nothing is typed, beside what adds it. Whether it is to
    /// be.
    fn end(&mut self, ui: &mut Ui, free: &str) -> bool {
        let button = TextStyle::Button.resolve(ui.style());
        let button = text_width(ui, of(ADD), &button).ceil() + 2.0 * ui.spacing().button_padding.x;
        let row = Layout::left_to_right(Align::Max);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), row, |ui| {
            ui.spacing_mut().item_spacing.x = APART;
            let font = TextStyle::Body.resolve(ui.style());
            let wide = ui.available_width() - APART - button;
            let entered = self.field(
                ui,
                (Field::Name, tr_mark!("Name"), free),
                (wide, [font.clone(), font]),
            );
            let add = Button::new(of(ADD)).min_size(vec2(button, INPUT));
            ui.add(add.with_class(PRIMARY)).clicked() || entered
        })
        .inner
    }

    /// The channel that the fields ask for, `free` its name where none is typed.
    fn asked(&self, with: &With<'_>, free: String) -> Result<Derive, Missing> {
        let missing = |at, why: &str| Missing {
            why: why.to_owned(),
            at,
        };
        let wants = inputs(self.make, with.choices);
        let empty = (0..wants.len()).find(|&i| self.from[i].is_empty());
        if let Some(i) = empty {
            let why = tr!("There's no channel for {name}.", name = wants[i].0);
            return Err(missing(At::Input(i), &why));
        }
        let name = match self.text(Field::Name) {
            "" => free,
            typed => typed.to_owned(),
        };
        let from = self.from.clone();
        let rule = match self.make {
            Make::Power => Rule::Power { from },
            Make::Difference => Rule::Difference { from },
            Make::Current => self.sensor(from.into_iter().next().unwrap_or_default(), &missing)?,
        };
        Ok(Derive { name, rule })
    }

    fn sensor(&self, from: String, missing: &dyn Fn(At, &str) -> Missing) -> Result<Rule, Missing> {
        let given = |field| Some(self.text(field).to_owned()).filter(|t| !t.is_empty());
        if self.by_output {
            let says = |field| {
                let why = tr!("Say what its output stands for, such as 100 mV for 1 mA.");
                given(field).ok_or_else(|| missing(At::Field(field), why))
            };
            return Ok(Rule::Sensor {
                from,
                output: says(Field::Output)?,
                reading: says(Field::Reading)?,
                zero: given(Field::AtZero),
            });
        }
        let shunt = self.text(Field::Shunt);
        if product(shunt, "1").is_none() {
            let why = tr!("Give the shunt's resistance, in Ω.");
            return Err(missing(At::Field(Field::Shunt), why));
        }
        let gain = given(Field::Gain).unwrap_or_else(|| "1".into());
        let Some(volts) = product(shunt, &gain) else {
            let why = tr!("The gain is a number over 0.");
            return Err(missing(At::Field(Field::Gain), why));
        };
        // A volt for each amp is a millivolt for each milliamp.
        Ok(Rule::Sensor {
            from,
            output: format!("{volts} mV"),
            reading: "1 mA".into(),
            zero: given(Field::Zero).map(|zero| format!("{} mV", zero.replace(',', "."))),
        })
    }
}

fn strong() -> FontFamily {
    desktop::Role::Instruction.font().family
}

/// The button that goes on from the channel chosen to its levels. Whether it was pressed.
fn set_levels(ui: &mut Ui) -> bool {
    let size = vec2(ui.available_width(), INPUT);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.add(
            Button::new(of(SET_LEVELS))
                .min_size(vec2(0.0, INPUT))
                .with_class(PRIMARY),
        )
        .clicked()
    })
    .inner
}

/// The button for what `words` say, under what `draw` draws of it, which is `on` where that is what is
/// worked out.
fn tile(
    ui: &mut Ui,
    p: &Palette,
    (words, on): (&str, bool),
    wide: f32,
    draw: impl FnOnce(&Ui, Rect),
) -> Response {
    let (at, r) = ui.allocate_exact_size(vec2(wide, TILE), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, words));
    if on || r.hovered() {
        ui.painter().rect_filled(at, ROUND, p.wash);
    }
    let edge = match on {
        true => Stroke::new(2.0, p.ink),
        false => Stroke::new(1.0, p.rule),
    };
    let round = CornerRadius::same(ROUND as u8);
    (ui.painter()).rect_stroke(at, round, edge, StrokeKind::Inside);
    let size = drawings::MAKE;
    let drawn = Rect::from_min_size(pos2(at.center().x - size.x / 2.0, at.top() + 7.0), size);
    draw(ui, drawn);
    let family = if on {
        strong()
    } else {
        FontFamily::Proportional
    };
    let font = FontId::new(TextStyle::Body.resolve(ui.style()).size, family);
    let foot = pos2(at.center().x, at.bottom() - 6.0);
    (ui.painter()).text(foot, Align2::CENTER_BOTTOM, words, font, p.ink);
    r
}

/// The dropdown for the channel at the input `word`, `wide`, of those it can be.
fn chooser(
    ui: &mut Ui,
    (word, wide): (&str, f32),
    among: &[&Choice],
    key: &mut String,
) -> Response {
    let now = among.iter().find(|c| c.key == *key);
    let whole = |r: Response, c: &Choice| match c.shown == c.name {
        true => r,
        false => r.on_hover_text(&c.name),
    };
    let chooser = ComboBox::from_id_salt(("worked out from", word))
        .width(wide)
        .truncate()
        .selected_text(now.map_or("", |c| c.shown.as_str()))
        .show_ui(ui, |ui| {
            for c in among {
                let r = ui.selectable_value(key, c.key.clone(), &c.shown);
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, *key == c.key, &c.name));
                whole(r, c);
            }
        });
    named(ui, &chooser.response, word);
    match now {
        Some(c) => whole(chooser.response, c),
        None => chooser.response,
    }
}

/// The room for what it comes to, under a line, and for its greatest value over its least. Or `why`
/// there is nothing, said in that room, so that nothing under it moves but for words too long for it.
fn result_room(ui: &mut Ui, p: &Palette, why: Option<&str>) -> Option<(Rect, Rect)> {
    let wide = ui.available_width();
    let said = why.map(|why| {
        let font = TextStyle::Body.resolve(ui.style());
        let ink = ui.visuals().error_fg_color;
        (ui.painter()).layout(why.to_owned(), font, ink, wide - 2.0 * ACROSS)
    });
    let tall = said.as_ref().map_or(0.0, |said| said.size().y + ACROSS);
    let size = vec2(wide, APART + RESULT.max(tall));
    let (at, _) = ui.allocate_exact_size(size, Sense::hover());
    let line = Stroke::new(1.0, p.hair);
    ui.painter().hline(at.x_range(), at.top(), line);
    let at = at.with_min_y(at.top() + APART);
    if let Some(said) = said {
        ui.painter().rect_filled(at, UNDER, p.wash);
        let up = (at.height() - said.size().y) / 2.0;
        let words = Rect::from_min_size(at.min + vec2(ACROSS, up), said.size());
        let mut inside = ui.new_child(UiBuilder::new().max_rect(words));
        let said = inside.add(Label::new(said));
        live(ui, said.id);
        return None;
    }
    let result = at.with_max_x(at.right() - REACH - ACROSS);
    ui.painter().rect_filled(result, UNDER, p.wash);
    Some((result, at.with_min_x(at.right() - REACH)))
}
