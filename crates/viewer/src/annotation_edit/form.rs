//! The form that shows one annotation: its fields as typed, what the reader changed of them, and
//! its acts.

use eframe::egui;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::modal::Rows;
use escapement_tickwave_egui::panel::menu_item;
use escapement_tickwave_egui::panel::pick::{self, Choice, Pick};
use escapement_tickwave_egui::view::readouts::format_interval;
use escapement_tickwave_egui::view::time::{parse_time, to_ticks};
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind};
use escapement_tickwave_format::annotations::{Annotation, MeasureKind, Time};
use escapement_tickwave_format::edit::{Fields, MeasureField};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_present::rank;

use super::Plot;
use crate::capture_words::time_of;
use crate::keys::{self, VIEWS};
use crate::lines::named;
use crate::look;

/// The Channels picker's words for an annotation on every channel.
pub const EVERY: &str = "Every channel";

/// What the form shows: a new annotation, one of the hand-written file's, or a generated one, by
/// its place among the list's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shows {
    New,
    Own(usize),
    Generated(usize),
}

/// What an alias takes from the annotation it names, shown in its empty fields as hints, and its
/// span, in the list's words, and channels, shown in its fields that are off.
#[derive(Default)]
struct Named {
    label: Option<String>,
    kind: Option<String>,
    text: Option<String>,
    span: Option<(String, String)>,
    channels: Vec<String>,
}

pub struct Draft {
    pub shows: Shows,
    /// The fields as the form showed them when it opened: what it differs from.
    pub original: Fields,
    pub edited: Fields,
    pub start: String,
    pub end: String,
    /// The times as the form showed them when it opened, and the ticks they were moved by.
    times: (String, String, i64),
    /// The ticks the times are shown moved by: the move of the channels ticked.
    pub moved: i64,
    pub id_typed: bool,
    named: Named,
}

impl Draft {
    /// `tb` the recording's timebase: the times a form can't change read as the list's do. Each
    /// time shows `moved` ticks later, where its note is drawn.
    pub fn new(
        shows: Shows,
        original: Fields,
        named: Option<&Annotation>,
        tb: Ratio,
        moved: i64,
    ) -> Self {
        let words = |t: i64| read_only_time(t.saturating_add(moved), tb);
        let named = named.map_or_else(Named::default, |a| Named {
            label: a.label.clone(),
            kind: a.kind.clone(),
            text: a.text.clone(),
            span: Some((words(a.start), a.end.map(words).unwrap_or_default())),
            channels: a.channels.clone(),
        });
        let time = |t: Option<&Time>| match (shows, t) {
            (Shows::Generated(_), Some(Time::Ticks(t))) => words(*t),
            _ => shifted(&time_text(t), moved, tb),
        };
        let (start, end) = match (&original.target, &named.span) {
            (Some(_), Some((start, end))) => (start.clone(), end.clone()),
            _ => (time(original.start.as_ref()), time(original.end.as_ref())),
        };
        Self {
            shows,
            times: (start.clone(), end.clone(), moved),
            start,
            end,
            moved,
            edited: original.clone(),
            original,
            id_typed: shows != Shows::New,
            named,
        }
    }

    /// The channels the form has ticked: an alias's own, else those of the annotation it names.
    pub fn ticked(&self) -> Vec<String> {
        match (&self.edited.channels, &self.edited.target) {
            (Some(on), _) => on.clone(),
            (None, Some(_)) => self.named.channels.clone(),
            (None, None) => Vec::new(),
        }
    }

    /// The times shown `by` ticks later, as they were opened too, so the form differs no more
    /// than it did: the note's channel moved.
    pub fn shift(&mut self, by: i64, tb: Ratio) {
        if by == 0 {
            return;
        }
        for time in [
            &mut self.start,
            &mut self.end,
            &mut self.times.0,
            &mut self.times.1,
        ] {
            *time = shifted(time, by, tb);
        }
        self.moved += by;
        self.times.2 += by;
    }

    /// The form as it stands is what it differs from from now on: a new annotation's span and id
    /// once taken.
    pub fn opened(&mut self) {
        self.original = self.edited.clone();
        self.times = (self.start.clone(), self.end.clone(), self.moved);
    }

    /// Where `plot` has a new annotation, into the time fields; false where nowhere.
    pub fn take_span(&mut self, plot: &Plot, tb: Ratio) -> bool {
        let Some(span) = plot.span() else {
            return false;
        };
        self.start = time_of(span.start, tb);
        self.end = match span.is_empty() {
            true => String::new(),
            false => time_of(span.end, tb),
        };
        true
    }

    /// The form differs from the annotation it shows, or from a new one as it opened.
    pub fn differs(&self) -> bool {
        self.edited.changes_from(&self.original) != Default::default()
            || (&self.start, &self.end) != (&self.times.0, &self.times.1)
    }

    pub fn is_timed(&self) -> bool {
        self.edited.target.is_none()
    }

    /// The form as the file's fields, each time `tb`'s ticks earlier by the move it is shown
    /// with: the file holds a note unmoved.
    pub fn fields(&self, tb: Ratio) -> Fields {
        let mut fields = self.edited.clone();
        if self.is_timed() {
            let back = |t: &str| shifted(t, -self.moved, tb);
            fields.start = time_value(&back(&self.start), self.original.start.as_ref());
            fields.end = time_value(&back(&self.end), self.original.end.as_ref());
        } else {
            fields.start = None;
            fields.end = None;
        }
        fields
    }

    /// What the reader changed of the annotation the form opened on (`Fields::changes_from`). A time
    /// that stands as it did then is as the file has it, however a move words it.
    pub fn changes(&self, tb: Ratio) -> (Fields, Vec<String>) {
        let was = &self.original;
        let mut now = self.fields(tb);
        // An alias has no times, so one that gains or loses its reference gives them up or takes
        // those shown.
        if was.target.is_some() == now.target.is_some() && self.moved == self.times.2 {
            if self.start == self.times.0 {
                now.start = was.start.clone();
            }
            if self.end == self.times.1 {
                now.end = was.end.clone();
            }
        }
        now.changes_from(was)
    }

    /// An id from the label, else the label an alias takes, else the kind, unlike every other.
    pub fn suggest_id(&mut self, entries: &[Fields]) {
        let label = (self.edited.label.as_deref())
            .filter(|l| !l.is_empty())
            .or(self.named.label.as_deref())
            .or(self.edited.kind.as_deref())
            .unwrap_or_default();
        let base = label
            .split(|c: char| !c.is_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase();
        let base: String = base.chars().take(40).collect();
        let base = base.trim_end_matches('-');
        let base = if base.is_empty() { "annotation" } else { base };
        let taken = |id: &str| entries.iter().any(|entry| entry.id.as_deref() == Some(id));
        self.edited.id = std::iter::once(base.to_owned())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|id| !taken(id));
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        channels: &[ChannelInfo],
        roles: &[String],
        entries: &[Fields],
        kinds: &[String],
    ) {
        let editable = !matches!(self.shows, Shows::Generated(_));
        let timed = editable && self.is_timed();
        let rows = Rows::new(
            ui,
            [
                "Label",
                "Start",
                "Channels",
                "Kind",
                "Reference",
                "Paint",
                "Text",
            ],
        );
        let ink = ui.visuals().weak_text_color();
        let name = |words: &str| egui::RichText::new(words).color(ink);
        // An empty field the file gives is empty; one left out is the named annotation's.
        fn hint<'a>(own: &Option<String>, named: &'a Option<String>) -> &'a str {
            let named = named.as_deref().filter(|_| own.as_deref() != Some(""));
            named.unwrap_or("")
        }
        rows.row(ui, name("Label"), |ui, label| {
            let hinted = hint(&self.edited.label, &self.named.label);
            if optional_text(ui, label, &mut self.edited.label, hinted, editable) && !self.id_typed
            {
                self.suggest_id(entries);
            }
        });
        rows.row(ui, name("Start"), |ui, label| {
            pair(ui, "End", |ui, end| {
                let (text, hint, label) = match end {
                    None => (&mut self.start, "ticks or time with units", label),
                    Some(end) => (&mut self.end, "none for a point", end),
                };
                let field = egui::TextEdit::singleline(text).hint_text(hint);
                wide(ui, timed, field).labelled_by(label.id);
            });
        });
        rows.row(ui, name("Channels"), |ui, _| {
            ui.add_enabled_ui(timed, |ui| self.channels(ui, palette, channels));
        });
        rows.row(ui, name("Kind"), |ui, label| {
            pair(ui, "ID", |ui, id| match id {
                None => {
                    let hinted = hint(&self.edited.kind, &self.named.kind);
                    ui.add_enabled_ui(editable, |ui| {
                        kind_field(ui, palette, label, &mut self.edited.kind, kinds, hinted);
                    });
                }
                Some(id) => {
                    let hint = "stable name";
                    self.id_typed |= optional_text(ui, id, &mut self.edited.id, hint, editable);
                }
            });
        });
        rows.row(ui, name("Reference"), |ui, label| {
            let hint = "generated ID or decoded citation";
            optional_text(ui, label, &mut self.edited.target, hint, editable);
        });
        rows.row(ui, name("Paint"), |ui, _| {
            pair(ui, "Measure", |ui, measure| {
                ui.add_enabled_ui(editable, |ui| match measure {
                    None => self.paint(ui, roles),
                    Some(_) => self.measure(ui, channels),
                });
            });
        });
        rows.row(ui, name("Text"), |ui, label| {
            let mut text = self.edited.text.clone().unwrap_or_default();
            let hint = hint(&self.edited.text, &self.named.text);
            let field = egui::TextEdit::multiline(&mut text)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text(hint);
            let field = ui.add_enabled(editable, field).labelled_by(label.id);
            if field.changed() {
                self.edited.text = (!text.is_empty()).then_some(text);
            }
        });
    }

    fn paint(&mut self, ui: &mut egui::Ui, roles: &[String]) {
        let menu = egui::ComboBox::from_id_salt("annotation paint")
            .width(ui.available_width())
            .truncate()
            .selected_text(self.edited.paint.as_deref().unwrap_or("None"))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.edited.paint, None, "None");
                for role in roles {
                    ui.selectable_value(&mut self.edited.paint, Some(role.clone()), role);
                }
            });
        named(ui, &menu.response, "Paint");
    }

    fn measure(&mut self, ui: &mut egui::Ui, channels: &[ChannelInfo]) {
        let title = self.edited.measure.as_ref().map_or_else(
            || "None".to_owned(),
            |m| format!("{} {}", m.channel, m.what).trim_start().to_owned(),
        );
        let menu = egui::ComboBox::from_id_salt("annotation measure")
            .width(ui.available_width())
            .truncate()
            .selected_text(title)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.edited.measure, None, "None");
                for c in channels.iter().filter(|c| c.kind == ChannelKind::Digital) {
                    for what in ["rate", "period", "duration"] {
                        let measure = MeasureField {
                            channel: c.name.clone(),
                            what: what.into(),
                        };
                        let words = format!("{} {what}", c.name);
                        ui.selectable_value(&mut self.edited.measure, Some(measure), words);
                    }
                }
            });
        named(ui, &menu.response, "Measure");
    }

    /// The Channels picker: the recording's channels filtered as the reader types, the ones the
    /// annotation is on ticked. It says "Every channel", the one, or how many; an alias's says
    /// its own channels, else those of the annotation it names.
    fn channels(&mut self, ui: &mut egui::Ui, palette: &Palette, channels: &[ChannelInfo]) {
        let names: Vec<&str> = channels.iter().map(|c| c.name.as_str()).collect();
        let on = self.ticked();
        let choices: Vec<Choice<'_>> = (names.iter())
            .map(|n| Choice::new(n).ticked(on.iter().any(|o| o == n)))
            .collect();
        let many = |n: usize| format!("{n} channels");
        let says = match on.as_slice() {
            [] => EVERY.to_owned(),
            [one] => one.clone(),
            _ => many(on.len()),
        };
        let width = ui.available_width();
        let id = ui.make_persistent_id("annotation channels");
        let (_, taken) = pick::pick(
            ui,
            palette,
            &Pick::new(id, says, "Channels", &choices)
                .width(width)
                .multi(true),
        );
        if let Some(k) = taken {
            let name = names[k];
            let mut chosen: Vec<&str> = on.iter().map(String::as_str).collect();
            match chosen.iter().position(|c| *c == name) {
                Some(at) => {
                    chosen.remove(at);
                }
                None => chosen.push(name),
            }
            // In the recording's order, as the web's picker keeps them.
            let kept: Vec<String> = (names.iter())
                .filter(|n| chosen.contains(n))
                .map(|n| n.to_string())
                .collect();
            self.edited.channels = (!kept.is_empty()).then_some(kept);
        }
    }
}

/// The Kind field: free text, with a popup under it of the kinds the sidecar names that match
/// what is typed, ranked as the browser's lists rank theirs; ↑ ↓ light one and Enter or a click
/// takes it.
fn kind_field(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &egui::Response,
    value: &mut Option<String>,
    kinds: &[String],
    hint: &str,
) {
    #[derive(Clone, Copy, Default)]
    struct Open {
        open: bool,
        lit: usize,
        below: Option<egui::Rect>,
    }
    let id = ui.make_persistent_id("annotation kind");
    let mut text = value.clone().unwrap_or_default();
    let field = egui::TextEdit::singleline(&mut text)
        .id(id.with("field"))
        .hint_text(hint);
    let field = wide(ui, true, field).labelled_by(label.id);
    let mut o: Open = ui.data(|d| d.get_temp(id).unwrap_or_default());
    let matches: Vec<usize> = (rank(&text, kinds).into_iter())
        .map(|(k, _)| k)
        .filter(|&k| kinds[k] != text)
        .collect();
    if field.gained_focus() || field.changed() {
        o.open = true;
        o.lit = 0;
    }
    let [down, up, enter, escape] = [
        egui::Key::ArrowDown,
        egui::Key::ArrowUp,
        egui::Key::Enter,
        egui::Key::Escape,
    ]
    .map(|key| VIEWS.pressed(ui.ctx(), keys::CHOICES, key));
    let mut taken = None;
    if o.open && !matches.is_empty() {
        if field.has_focus() && down {
            o.lit = (o.lit + 1) % matches.len();
        }
        if field.has_focus() && up {
            o.lit = (o.lit + matches.len() - 1) % matches.len();
        }
        if field.lost_focus() && enter {
            taken = matches.get(o.lit).copied();
            field.request_focus();
        }
        if escape {
            o.open = false;
        }
    }
    // Over the popup, a layer above the field's: the press there takes the focus off the field,
    // and the popup stays for the click.
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let pointer_over = (o.below).zip(pointer).is_some_and(|(r, p)| r.contains(p));
    if !field.has_focus() && !pointer_over && taken.is_none() {
        o.open = false;
    }
    o.lit = o.lit.min(matches.len().saturating_sub(1));
    let shown = o.open && !matches.is_empty() && taken.is_none();
    o.below = None;
    if let Some(r) = egui::Popup::from_response(&field)
        .id(id.with("popup"))
        .open(shown)
        .width(field.rect.width())
        .show(|ui| {
            for (i, &k) in matches.iter().enumerate() {
                let fill = match i == o.lit {
                    true => palette.wash,
                    false => egui::Color32::TRANSPARENT,
                };
                let r = egui::Frame::new()
                    .fill(fill)
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Button::new(&kinds[k]).frame(false))
                    })
                    .inner;
                if r.hovered() {
                    o.lit = i;
                }
                if r.clicked() {
                    taken = Some(k);
                }
            }
        })
    {
        o.below = Some(r.response.rect);
    }
    if let Some(k) = taken {
        text = kinds[k].clone();
        o.open = false;
    }
    ui.data_mut(|d| d.insert_temp(id, o));
    if text != value.as_deref().unwrap_or("") {
        *value = (!text.is_empty()).then_some(text);
    }
}

/// The form's fields of a generated annotation, which it shows read-only.
pub fn fields_of(a: &Annotation) -> Fields {
    Fields {
        id: Some(a.id.clone()),
        start: Some(Time::Ticks(a.start)),
        end: a.end.map(Time::Ticks),
        channels: (!a.channels.is_empty()).then(|| a.channels.clone()),
        label: a.label.clone(),
        kind: a.kind.clone(),
        text: a.text.clone(),
        paint: a.paint.clone(),
        measure: a.measure.as_ref().map(|m| MeasureField {
            channel: m.channel.clone(),
            what: match m.what {
                MeasureKind::Rate => "rate",
                MeasureKind::Period => "period",
                MeasureKind::Duration => "duration",
            }
            .into(),
        }),
        target: None,
    }
}

/// What was pressed of the form's acts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Submit,
    Done,
    Take,
    Name,
    Delete,
}

/// The form's acts, from the left: Add or Apply, Done, and the ⋯ menu. The form's is what it
/// `shows`, and whether that has times of its own.
pub fn acts(ui: &mut egui::Ui, shows: Option<(Shows, bool)>) -> Option<Act> {
    let (shows, timed) = shows.unzip();
    let editable = matches!(shows, Some(Shows::New | Shows::Own(_)));
    let mut act = None;
    let words = match shows {
        Some(Shows::Own(_)) => "Apply",
        _ => "Add",
    };
    if ui.add_enabled(editable, look::prime(words)).clicked() {
        act = Some(Act::Submit);
    }
    if ui.button("Done").clicked() {
        act = Some(Act::Done);
    }
    let menu = ui.menu_button("⋯", |ui| {
        let takes = editable && timed == Some(true);
        for (can, words, does) in [
            (takes, "Take the selection", Act::Take),
            (
                matches!(shows, Some(Shows::Generated(_))),
                "Name it",
                Act::Name,
            ),
            (matches!(shows, Some(Shows::Own(_))), "Delete…", Act::Delete),
        ] {
            if menu_item(ui, can, egui::Button::new(words)) {
                act = Some(does);
            }
        }
    });
    named(ui, &menu.response, "More for the annotation");
    act
}

/// The field of `value`, called by `label`, off where not `enabled`. Whether the reader changed it.
fn optional_text(
    ui: &mut egui::Ui,
    label: &egui::Response,
    value: &mut Option<String>,
    hint: &str,
    enabled: bool,
) -> bool {
    let mut text = value.clone().unwrap_or_default();
    let field = egui::TextEdit::singleline(&mut text).hint_text(hint);
    let changed = wide(ui, enabled, field).labelled_by(label.id).changed();
    if changed {
        *value = (!text.is_empty()).then_some(text);
    }
    changed
}

/// `field` across the room there is, as tall as a button.
fn wide(ui: &mut egui::Ui, enabled: bool, field: egui::TextEdit<'_>) -> egui::Response {
    let size = egui::vec2(ui.available_width(), look::TALL);
    let field = field.min_size(size).desired_width(size.x);
    ui.add_enabled(enabled, field)
}

/// Two fields side by side in a form's row, the second called `name`: `add` lays each out, the
/// second given its name's label.
fn pair(
    ui: &mut egui::Ui,
    name: &str,
    mut add: impl FnMut(&mut egui::Ui, Option<&egui::Response>),
) {
    /// The second name's column, as wide in every row.
    const NAME: f32 = 58.0;
    let gap = ui.spacing().item_spacing.x;
    let field = ((ui.available_width() - NAME - 2.0 * gap) / 2.0).floor();
    ui.horizontal(|ui| {
        look::cell(ui, field, |ui| add(ui, None));
        let name = egui::RichText::new(name).color(ui.visuals().weak_text_color());
        let name = look::cell(ui, NAME, |ui| ui.label(name));
        look::cell(ui, ui.available_width(), |ui| add(ui, Some(&name)));
    });
}

/// A time a form shows but can't change, to the recording's own tick, its no-break space a space, as
/// the web's form writes one.
fn read_only_time(tick: i64, tb: Ratio) -> String {
    format_interval(tick, tb, Ratio::ONE).replace('\u{a0}', " ")
}

fn time_text(time: Option<&Time>) -> String {
    match time {
        Some(Time::Ticks(tick)) => tick.to_string(),
        Some(Time::Text(text)) => text.clone(),
        None => String::new(),
    }
}

/// A form's time `by` ticks of `tb` later: ticks, or a time with its unit, as the page's `shifted`
/// writes it. One that reads as neither stays as it is.
fn shifted(text: &str, by: i64, tb: Ratio) -> String {
    if by == 0 || text.trim().is_empty() {
        return text.to_owned();
    }
    let t = text.trim();
    let tick = match t.parse::<i64>() {
        Ok(tick) => Some(tick),
        Err(_) => parse_time(t).and_then(|spec| to_ticks(&spec, tb)),
    };
    match tick {
        Some(tick) => match crate::carry::time_value(tick.saturating_add(by), tb) {
            Time::Ticks(tick) => tick.to_string(),
            Time::Text(text) => text,
        },
        None => text.to_owned(),
    }
}

fn time_value(text: &str, original: Option<&Time>) -> Option<Time> {
    if text == time_text(original) {
        return original.cloned();
    }
    let text = text.trim();
    (!text.is_empty()).then(|| match text.parse() {
        Ok(tick) => Time::Ticks(tick),
        Err(_) => Time::Text(text.to_owned()),
    })
}
