//! What a decoder's form is laid out of: a wire's channel beside a small trace of it, and a setting's
//! control by its type, under its name and over what it is where nobody says otherwise.

use std::ops::{BitOrAssign, Range};

use egui::{
    Align, Align2, Button, Color32, ComboBox, Label, Layout, Response, RichText, Role, Sense,
    TextEdit, TextStyle, Ui, Vec2, WidgetInfo, vec2,
};
use escapement_tickwave_decode::{LinesDecl, PortDecl, SettingDecl, SettingType, grouped};
use escapement_tickwave_present::decoding::Running;
use escapement_tickwave_present::decoding::settings::{self, Typed, default_of};
use escapement_tickwave_words::{tr, tr_n};

use super::{Stack, quiet};
use crate::cells::cut_name;
use crate::controls;
use crate::icons::{self, Mark, named};
use crate::keys::{self, KEYS};
use crate::layout::Name;
use crate::modal::words_font;
use crate::palette::Palette;
use crate::pick;
use crate::pictures::Pictures;
use crate::viewer::Viewer;

/// How tall a field is, and the room between it and what is beside it.
const TALL: f32 = 30.0;
const ACROSS: f32 = 10.0;
/// Between two wires, and between the parts of a setting.
pub(super) const WIRES_APART: f32 = 6.0;
const PARTS: f32 = 3.0;
/// The most of a wire's name before it wraps.
const NAMES: f32 = 98.0;
/// A wire's small trace, and in a window as narrow as `NARROW`.
const TRACE: Vec2 = vec2(132.0, 24.0);
const TRACE_NARROW: Vec2 = vec2(96.0, 28.0);
const NARROW: f32 = 640.0;

/// What the reader did in a form's controls.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Did {
    /// One holds something else.
    pub changed: bool,
    /// What they hold is to be made.
    pub takes: bool,
    /// Enter was pressed in a field.
    pub entered: bool,
}

impl Did {
    pub fn chose() -> Self {
        Self {
            changed: true,
            takes: true,
            entered: false,
        }
    }
}

impl BitOrAssign for Did {
    fn bitor_assign(&mut self, other: Self) {
        self.changed |= other.changed;
        self.takes |= other.takes;
        self.entered |= other.entered;
    }
}

/// `words` as what is said under a field, smaller than it.
pub(super) fn small(ui: &Ui, words: RichText) -> RichText {
    let body = TextStyle::Body.resolve(ui.style()).size;
    words.size((0.9 * body).round())
}

/// A row as wide as there is room: `label` in a column `wide`, then what `add` lays out.
fn row<R>(
    ui: &mut Ui,
    (label, wide): (RichText, f32),
    add: impl FnOnce(&mut Ui, &Response) -> R,
) -> R {
    let size = vec2(ui.available_width(), TALL);
    let middle = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(size, middle, |ui| {
        ui.spacing_mut().item_spacing.x = ACROSS;
        ui.spacing_mut().interact_size.y = TALL;
        let cell = ui.allocate_ui_with_layout(vec2(wide, TALL), middle, |ui| {
            ui.set_width(wide);
            ui.add(Label::new(label).wrap())
        });
        add(ui, &cell.inner)
    })
    .inner
}

fn wide_of(ui: &Ui, words: &str) -> f32 {
    let (font, ink) = (words_font(ui), ui.visuals().text_color());
    let words = words.to_owned();
    let laid = ui.fonts_mut(|f| f.layout_no_wrap(words, font, ink));
    laid.size().x.ceil() + 1.0
}

/// `words`, and beside them the field that `add` lays out.
pub(super) fn beside<R>(
    ui: &mut Ui,
    p: &Palette,
    words: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let wide = wide_of(ui, words);
    let words = RichText::new(words).color(p.ink);
    row(ui, (words, wide), |ui, _| add(ui))
}

/// A field of words as wide as there is room, which says `hint` while it is empty.
pub(super) fn words(ui: &mut Ui, text: &mut String, hint: &str, name: &str) -> (Did, Response) {
    let edit = TextEdit::singleline(text).hint_text(hint);
    typed(ui, edit, ui.available_width(), name)
}

/// The field `edit`, whose text is to be made on Enter, which leaves the focus there, or as it is
/// left.
fn typed(ui: &mut Ui, edit: TextEdit<'_>, wide: f32, name: &str) -> (Did, Response) {
    let edit = edit.align(Align2::LEFT_CENTER);
    let r = ui.add_sized(vec2(wide, TALL), edit);
    named(&r, name);
    let left = r.lost_focus();
    let entered = left && KEYS.pressed(ui.ctx(), keys::FORM, egui::Key::Enter);
    if entered {
        r.request_focus();
    }
    let did = Did {
        changed: r.changed(),
        takes: left,
        entered,
    };
    (did, r)
}

/// One of the two ways the settings stand: whether it is the way they do, and `can` be; the `first` of
/// the two or the last.
pub(super) fn way(ui: &mut Ui, words: &str, (on, can): (bool, bool), first: bool) -> Response {
    let corners = controls::end(ui, first);
    let button = Button::selectable(on, words).corner_radius(corners);
    ui.add_enabled(can, button.frame_when_inactive(true))
}

/// The wires of a decoder, a row each: its name, its channel, and what that did.
pub(super) struct Wires<'a> {
    p: &'a Palette,
    names: f32,
    trace: Vec2,
}

/// One of them.
pub(super) struct Wire<'a> {
    /// What the form calls its decoder.
    pub called: &'a str,
    pub port: &'a PortDecl,
    /// Its channel by its place in the recording, over the window.
    pub trace: Option<(usize, Range<i64>)>,
}

impl<'a> Wires<'a> {
    /// The rows of the wires and the runs of lines that `words` names.
    pub fn new(ui: &Ui, p: &'a Palette, words: impl Iterator<Item = String>) -> Self {
        let widest = words.map(|w| wide_of(ui, &w)).fold(0.0, f32::max);
        Self {
            p,
            names: widest.min(NAMES),
            trace: match ui.ctx().content_rect().width() <= NARROW {
                true => TRACE_NARROW,
                false => TRACE,
            },
        }
    }

    fn name(&self, words: &str) -> (RichText, f32) {
        (RichText::new(words).color(self.p.ink), self.names)
    }

    /// How wide a wire's channel is in the row `ui`.
    fn field(&self, ui: &Ui) -> f32 {
        ui.available_width() - self.trace.x - ACROSS
    }

    /// How many of the lines `l` of the form's table `t` there are.
    pub fn count(&self, ui: &mut Ui, (t, l): (usize, &LinesDecl), count: &mut u8) {
        let says = |n: u8| match n {
            0 => tr!("none").to_owned(),
            n => n.to_string(),
        };
        row(ui, self.name(&l.name), |ui, label| {
            ComboBox::from_id_salt(("tickwave form lines", t, l.name.as_ref()))
                .selected_text(says(*count))
                .width(self.field(ui))
                .show_ui(ui, |ui| {
                    for &n in &l.counts {
                        ui.selectable_value(count, n, says(n));
                    }
                })
                .response
                .labelled_by(label.id);
        });
    }

    /// The row of a `wire` of the form's table `t`, on `channel`, and its chooser: of the recording's
    /// channels, each with its edges in all, and for one it can do without, none.
    pub fn wire(
        &self,
        ui: &mut Ui,
        stack: &Stack<'_>,
        (t, wire): (usize, &Wire<'_>),
        channel: &mut Option<String>,
        (pictures, viewer): (&mut Pictures, &Viewer),
    ) -> Response {
        let port = wire.port;
        let called = port.called();
        row(ui, self.name(&called), |ui, label| {
            if let Some(about) = &port.about {
                label.clone().on_hover_text(about.to_string());
            }
            let salt = ("tickwave form port", t, port.name.as_ref());
            let now = channel.clone();
            let now = now.as_deref();
            let (wide, shown) = (self.field(ui), now.map_or("none", |c| stack.name(c).shown));
            let room = wide - pick::width(ui, &[String::new()]);
            let words = cut_name(
                ui.painter(),
                shown,
                &words_font(ui),
                Color32::PLACEHOLDER,
                room,
            );
            let chooser = ComboBox::from_id_salt(salt)
                .width(wide)
                .selected_text(words.0)
                .show_ui(ui, |ui| {
                    if port.optional {
                        ui.selectable_value(channel, None, "none");
                    }
                    for c in stack.channels {
                        let name = stack.name(c);
                        let says = |name| channel_named(stack.running, c, name);
                        let on = channel.as_ref() == Some(c);
                        let r = ui.selectable_value(channel, Some(c.clone()), says(name.shown));
                        if name.is_short() {
                            let whole = says(name.whole);
                            r.widget_info(|| {
                                WidgetInfo::selected(Role::Button, ui.is_enabled(), on, &whole)
                            });
                            r.on_hover_text(whole);
                        }
                    }
                })
                .response;
            named(&chooser, &format!("{}: {called}", wire.called));
            if let Some(name) = now.map(|c| stack.name(c)).filter(Name::is_short) {
                (ui.ctx()).accesskit_node_builder(chooser.id, |node| node.set_value(name.whole));
            }
            let says = now.map(|c| channel_named(stack.running, c, stack.name(c).whole));
            let (rect, trace) = ui.allocate_exact_size(self.trace, Sense::hover());
            ui.painter().rect_filled(rect, 0.0, self.p.wash);
            if let Some((c, stretch)) = &wire.trace {
                let of = (*c, stretch.clone());
                pictures.draw(ui, (trace.id, rect), viewer, of, None, self.p);
            }
            match says {
                Some(says) => chooser.on_hover_text(says),
                None => chooser,
            }
        })
    }

    /// Words under a wire, past the names.
    pub fn past(&self, ui: &mut Ui, words: RichText) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(self.names + ACROSS);
            ui.add(Label::new(small(ui, words)).wrap());
        });
    }
}

/// A channel as a wire's chooser names it: with its edges in all where they are known.
fn channel_named(running: &Running, c: &str, shown: &str) -> String {
    match running.edges_of(c) {
        Some(n) => tr_n!(
            n,
            "{name} ({n} edge)",
            "{name} ({n} edges)",
            name = shown,
            n = grouped(n)
        ),
        None => shown.to_owned(),
    }
}

/// Lays out the `settings` two to a row, a list across both, each by `add`.
pub(super) fn grid(
    ui: &mut Ui,
    settings: &[&SettingDecl],
    mut add: impl FnMut(&mut Ui, &SettingDecl),
) {
    let wide = |decl: &SettingDecl| matches!(decl.ty, SettingType::List { .. });
    let whole = ui.available_width();
    let half = (whole - BETWEEN) / 2.0;
    let mut rest = settings;
    while let Some((&first, after)) = rest.split_first() {
        let second = after.first().filter(|next| !wide(first) && !wide(next));
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = BETWEEN;
            for decl in [Some(&first), second].into_iter().flatten() {
                let size = vec2(if wide(decl) { whole } else { half }, 0.0);
                ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                    ui.set_width(size.x);
                    ui.spacing_mut().item_spacing = vec2(6.0, PARTS);
                    ui.push_id(decl.name.as_ref(), |ui| add(ui, decl));
                });
            }
        });
        rest = &after[usize::from(second.is_some())..];
    }
}

/// Between two settings of a row.
const BETWEEN: f32 = 12.0;

/// What is said of a setting besides its value.
pub(super) struct Says<'a> {
    pub decl: &'a SettingDecl,
    /// It isn't as the recording has it, or its decoder.
    pub differs: bool,
    /// What the recording has, where that is something else.
    pub recorded: Option<String>,
    /// Its value was refused.
    pub marked: bool,
}

/// The setting `says` tells of, in a cell of its own: its name, its key on hover; one control of its
/// type holding `value`, what it does on hover; and its default. What the reader did, and its first
/// control.
pub(super) fn setting(
    ui: &mut Ui,
    p: &Palette,
    says: &Says<'_>,
    value: &mut Typed,
) -> (Did, Option<Response>) {
    let decl = says.decl;
    let ink = match says.differs || says.marked {
        true => p.ink,
        false => p.ink_2,
    };
    let name = settings::named(decl);
    ui.add(Label::new(RichText::new(name).color(ink)).wrap())
        .on_hover_text(decl.name.to_string());
    if says.marked {
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [&mut widgets.inactive, &mut widgets.hovered] {
            state.bg_stroke = egui::Stroke::new(1.0, p.fault_ink);
        }
    }
    let (did, mut control) = self::control(ui, p, (decl, name), value);
    if let (Some(control), Some(about)) = (&mut control, &decl.about) {
        *control = control.clone().on_hover_text(about.to_string());
    }
    if let Some(d) = default_of(decl) {
        let words = tr!("default {value}", value = settings::said(decl, &d));
        ui.add(Label::new(small(ui, quiet(p, words))).wrap());
    }
    if let Some(v) = &says.recorded {
        let words = tr!("recording's: {value}", value = v);
        ui.add(Label::new(small(ui, quiet(p, words))).wrap());
    }
    (did, control)
}

fn control(
    ui: &mut Ui,
    p: &Palette,
    (decl, name): (&SettingDecl, &str),
    value: &mut Typed,
) -> (Did, Option<Response>) {
    ui.spacing_mut().interact_size.y = TALL;
    let wide = ui.available_width();
    match (&decl.ty, value) {
        (SettingType::Flag { .. }, Typed::Flag(on)) => {
            let r = ui.checkbox(on, "");
            named(&r, name);
            let did = if r.changed() {
                Did::chose()
            } else {
                Did::default()
            };
            (did, Some(r))
        }
        (SettingType::Choice { names, .. }, Typed::Text(chosen)) => {
            let was = chosen.clone();
            let r = ComboBox::from_id_salt("tickwave form setting")
                .width(wide)
                .truncate()
                .selected_text(was.as_str())
                .show_ui(ui, |ui| {
                    for n in names {
                        ui.selectable_value(chosen, n.to_string(), n.as_ref());
                    }
                })
                .response;
            named(&r, name);
            let did = if *chosen == was {
                Did::default()
            } else {
                Did::chose()
            };
            (did, Some(r))
        }
        (SettingType::List { at_most, .. }, Typed::Rows(rows)) => {
            let entry = decl.entries.as_deref().unwrap_or("#");
            list(ui, p, (name, entry), rows, *at_most)
        }
        (_, Typed::Text(text)) => {
            let edit = TextEdit::singleline(text).font(p.figures.clone());
            let (did, r) = typed(ui, edit, wide, name);
            (did, Some(r))
        }
        _ => {
            ui.label(quiet(p, tr!("not shown here")));
            (Did::default(), None)
        }
    }
}

/// A field for each of `rows`, then one more to type a value into, while there is room for `at_most`.
fn list(
    ui: &mut Ui,
    p: &Palette,
    (name, entry): (&str, &str),
    rows: &mut Vec<String>,
    at_most: usize,
) -> (Did, Option<Response>) {
    if rows.len() < at_most && rows.last().is_none_or(|r| !r.trim().is_empty()) {
        rows.push(String::new());
    }
    let (mut did, mut first, mut gone) = (Did::default(), None, None);
    let last = rows.len() - 1;
    let numbers = wide_of(ui, &format!("{entry} {last}"));
    for (r, text) in rows.iter_mut().enumerate() {
        let new = text.is_empty();
        let which = quiet(p, format!("{entry} {r}"));
        row(ui, (which, numbers), |ui, _| {
            let wide = ui.available_width() - icons::SQUARE - ACROSS;
            let edit = TextEdit::singleline(text).font(p.figures.clone());
            let edit = edit.hint_text(if new && r == last { tr!("new") } else { "" });
            let (one, field) = typed(ui, edit, wide, &format!("{name}: {entry} {r}"));
            did |= one;
            first.get_or_insert(field);
            let remove = tr!("{name}: remove {entry} {number}", name, entry, number = r);
            if !new && icons::plain(ui, p, Mark::Shut, &remove).clicked() {
                gone = Some(r);
            }
        });
    }
    if let Some(r) = gone {
        rows.remove(r);
        did |= Did::chose();
    }
    (did, first)
}
