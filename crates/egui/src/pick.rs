//! A list of choices filtered as the reader types, ranked as the browser's lists rank theirs
//! (`present::rank`): the kinds a list shows, behind a button that opens it, and the decoder
//! dialog's add list, in place. A host shows one behind a button of its own with `pick`. The field
//! takes the focus as the list opens, the current choice lit and in sight; the arrows light another
//! and Enter takes it. A button's list closes on Escape or a press off it, and one of several
//! choices at once stays open as each is taken.

use egui::text::LayoutJob;
use egui::{
    Align2, Atom, AtomExt as _, Button, Id, Key, Popup, PopupCloseBehavior, Rect, Response,
    RichText, Role, Shape, TextEdit, TextFormat, Ui, Vec2, WidgetInfo, style::ScrollAnimation,
    vec2,
};
use escapement_tickwave_present::rank;

use crate::keys::{self, KEYS};
use crate::modal::button_width;
use crate::palette::Palette;

/// A choice in a filtered list: its words, whether it is ticked in a list of several choices at
/// once, words beside it, and what heads it and those after it.
#[non_exhaustive]
pub struct Choice<'a> {
    pub(crate) label: &'a str,
    pub(crate) ticked: Option<bool>,
    pub(crate) hint: Option<&'a str>,
    pub(crate) heading: Option<&'a str>,
}

impl<'a> Choice<'a> {
    /// A choice that says `label`, taken as the list closes.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            ticked: None,
            hint: None,
            heading: None,
        }
    }

    /// A checkbox, ticked where `on`: a choice in a list of several choices at once.
    pub fn ticked(mut self, on: bool) -> Self {
        self.ticked = Some(on);
        self
    }

    /// Words beside the choice, in the secondary ink.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    /// Words over the choice, which head it and those after it until something is typed.
    pub fn heading(mut self, heading: &'a str) -> Self {
        self.heading = Some(heading);
        self
    }
}

/// What a filtered list keeps between frames: what is typed in its field, and the choice lit.
#[derive(Clone, Default)]
struct Typed {
    text: String,
    lit: usize,
}

/// The list's width, whatever its choices: none coming or going as the reader types widens it.
const WIDTH: f32 = 260.0;

/// What a filtered list shows and how it takes a choice.
#[non_exhaustive]
pub struct Pick<'a> {
    /// What it keeps between frames is kept under it.
    pub(crate) id: Id,
    /// The button's words, and the least width it keeps, so it holds its place as they change.
    pub(crate) text: RichText,
    pub(crate) width: f32,
    /// The field's hint, which names the list.
    pub(crate) name: &'a str,
    pub(crate) choices: &'a [Choice<'a>],
    /// The place of the current choice, lit as the list opens.
    pub(crate) current: Option<usize>,
    /// With nothing typed, the choices at these places lead, in this order.
    pub(crate) first: &'a [usize],
    /// The list stays open as a choice is taken, for several at once.
    pub(crate) multi: bool,
}

impl<'a> Pick<'a> {
    /// A list of `choices` behind a button that says `text`, its field's hint `name`, keeping
    /// what is typed and lit under `id` between frames. The button is as wide as its words; one
    /// choice is taken at a time, the list closing as it is.
    pub fn new(
        id: Id,
        text: impl Into<RichText>,
        name: &'a str,
        choices: &'a [Choice<'a>],
    ) -> Self {
        Self {
            id,
            text: text.into(),
            width: 0.0,
            name,
            choices,
            current: None,
            first: &[],
            multi: false,
        }
    }

    /// The least width the button keeps: as wide as the widest words it can say, it holds its
    /// place as they change.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The place of the current choice: the list opens with it lit and in sight, in place of its
    /// first.
    pub fn current(mut self, current: impl Into<Option<usize>>) -> Self {
        self.current = current.into();
        self
    }

    /// With nothing typed, the choices at these places lead, in this order: the recent ones.
    pub fn first(mut self, first: &'a [usize]) -> Self {
        self.first = first;
        self
    }

    /// The list stays open as a choice is taken, for several at once.
    pub fn multi(mut self, multi: bool) -> Self {
        self.multi = multi;
        self
    }

    /// The choices that match what is `typed`, by their places, best first, and which of their
    /// characters do.
    fn matching(&self, typed: &str) -> Vec<(usize, Vec<u32>)> {
        let labels: Vec<&str> = self.choices.iter().map(|c| c.label).collect();
        let mut shown = rank(typed, &labels);
        if typed.trim().is_empty() {
            let lead: Vec<_> = (self.first.iter())
                .filter_map(|&k| shown.iter().position(|(c, _)| *c == k))
                .collect();
            let led: Vec<_> = lead.iter().map(|&p| shown[p].clone()).collect();
            shown.retain(|(c, _)| !self.first.contains(c));
            shown.splice(0..0, led);
        }
        shown
    }
}

/// The arrow at the right end of a dropdown's button, as egui draws its own.
fn arrow(ui: &Ui) -> Atom<'static> {
    Atom::paint(Vec2::splat(ui.spacing().icon_width), |ui, args| {
        let size = args.rect.size() * vec2(0.7, 0.45);
        let at = Rect::from_center_size(args.rect.center(), size);
        let ink = ui.visuals().text_color();
        ui.painter().add(Shape::rotated_triangle(at, 0.0, ink));
    })
    .atom_grow(true)
    .atom_align(Align2::RIGHT_CENTER)
}

/// How wide a dropdown's button is that has room for the widest of `words`.
pub fn width(ui: &Ui, words: &[String]) -> f32 {
    let widest = (words.iter())
        .map(|words| button_width(ui, words))
        .fold(0.0, f32::max);
    widest + ui.spacing().icon_spacing + ui.spacing().icon_width
}

/// The button `p.text` names, a dropdown's, and under it while it is open, the field and the
/// choices that match what is typed there, best first. The place among the choices of the one taken
/// this frame.
pub fn pick(ui: &mut Ui, palette: &Palette, p: &Pick<'_>) -> (Response, Option<usize>) {
    let (id, width, multi) = (p.id, p.width, p.multi);
    let words = (p.text.clone(), arrow(ui));
    let button = ui.add(Button::new(words).min_size(egui::vec2(width, 0.0)));
    button.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), p.text.text()));
    let opening = button.clicked() && !Popup::is_id_open(ui.ctx(), id.with("popup"));
    let mut taken = None;
    Popup::from_toggle_button_response(&button)
        .id(id.with("popup"))
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(WIDTH)
        .show(|ui| {
            // Named by the button that opened it, for assistive technology.
            taken = filtered(ui, palette, p, opening, Some(button.id));
        });
    if taken.is_some() && !multi {
        Popup::close_id(ui.ctx(), id.with("popup"));
    }
    (button, taken)
}

/// The field and the choices that match what is typed there, best first: what `pick` opens, and
/// the decoder dialog's add list. Typed afresh, the field focused, where `opening`; named by `by`
/// where given, else by its hint. The place among the choices of the one taken this frame.
pub(crate) fn filtered(
    ui: &mut Ui,
    palette: &Palette,
    p: &Pick<'_>,
    opening: bool,
    by: Option<Id>,
) -> Option<usize> {
    let mut taken = None;
    let mut t: Typed = ui.data_mut(|d| d.get_temp(p.id).unwrap_or_default());
    if opening {
        t = Typed::default();
    }
    let field = ui.add(
        TextEdit::singleline(&mut t.text)
            .desired_width(f32::INFINITY)
            .hint_text(p.name),
    );
    let field = match by {
        Some(by) => field.labelled_by(by),
        None => field,
    };
    if opening {
        field.request_focus();
    }
    let shown = p.matching(&t.text);
    let typed = !t.text.trim().is_empty();
    if opening || field.changed() {
        let current = p.current.filter(|_| !typed);
        let current = current.and_then(|k| shown.iter().position(|(c, _)| *c == k));
        t.lit = current.unwrap_or(0);
    }
    t.lit = t.lit.min(shown.len().saturating_sub(1));
    let [down, up, enter] = [Key::ArrowDown, Key::ArrowUp, Key::Enter]
        .map(|key| KEYS.pressed(ui.ctx(), keys::CHOICES, key));
    if !shown.is_empty() {
        if down {
            t.lit = (t.lit + 1) % shown.len();
        }
        if up {
            t.lit = (t.lit + shown.len() - 1) % shown.len();
        }
    }
    if field.lost_focus() && enter {
        taken = shown.get(t.lit).map(|(c, _)| *c);
        field.request_focus();
    }
    // The pointer lights only what is in sight.
    let brings = opening || field.changed() || down || up;
    egui::ScrollArea::vertical()
        .max_height(280.0)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if shown.is_empty() {
                ui.label(RichText::new("Nothing matches").color(palette.ink_2));
            }
            for (i, (c, matched)) in shown.iter().enumerate() {
                let choice = &p.choices[*c];
                let top = ui.cursor().top();
                if let Some(heading) = choice.heading.filter(|_| !typed) {
                    let words = RichText::new(heading).color(palette.ink_2);
                    in_line(ui).show(ui, |ui| ui.label(words));
                }
                let r = row(ui, palette, choice, matched, i == t.lit);
                if brings && i == t.lit {
                    let at = ui.min_rect().with_min_y(top);
                    ui.scroll_to_rect_animation(at, None, ScrollAnimation::none());
                }
                if r.hovered() {
                    t.lit = i;
                }
                if r.clicked() {
                    taken = Some(*c);
                }
            }
        });
    ui.data_mut(|d| d.insert_temp(p.id, t));
    taken
}

/// What holds a line of the list, in line with what the field holds.
fn in_line(ui: &Ui) -> egui::Frame {
    let room = egui::Margin::symmetric(ui.spacing().button_padding.x as i8, 2);
    egui::Frame::new().inner_margin(room)
}

/// The row of a `choice`, the characters of it that `matched` underlined, on the ink's wash while
/// it is `lit`, by the pointer or the arrows. A choice of several at once is a checkbox, ticked
/// while it is chosen.
fn row(
    ui: &mut Ui,
    palette: &Palette,
    choice: &Choice<'_>,
    matched: &[u32],
    lit: bool,
) -> Response {
    let words = marked(palette, choice, matched);
    let fill = match lit {
        true => palette.wash,
        false => egui::Color32::TRANSPARENT,
    };
    let row = in_line(ui).fill(fill).corner_radius(4.0);
    let row = row.show(ui, |ui| {
        ui.set_width(ui.available_width());
        match choice.ticked {
            Some(mut on) => ui.checkbox(&mut on, words),
            None => ui.add(Button::new(words).frame(false)),
        }
    });
    // By its text the row's name would run the two together.
    if let (None, Some(hint)) = (choice.ticked, choice.hint) {
        let name = format!("{}, {hint}", choice.label);
        (row.inner).widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    }
    row.inner
}

/// A choice's words, the characters of them that matched underlined, and its hint after.
fn marked(palette: &Palette, choice: &Choice<'_>, matched: &[u32]) -> LayoutJob {
    let mut job = LayoutJob::default();
    let plain = TextFormat::simple(palette.labels.clone(), palette.ink);
    for (k, ch) in choice.label.chars().enumerate() {
        let mut f = plain.clone();
        if matched.contains(&(k as u32)) {
            f.underline = egui::Stroke::new(1.0, palette.ink);
        }
        job.append(&ch.to_string(), 0.0, f);
    }
    if let Some(hint) = choice.hint {
        job.append(
            hint,
            12.0,
            TextFormat::simple(palette.labels.clone(), palette.ink_2),
        );
    }
    job
}

/// What a field offers under it keeps between frames.
#[derive(Clone, Copy, Default)]
struct Offers {
    /// The one that Enter takes: none until the arrows or the pointer light one.
    lit: Option<usize>,
    /// Where they lay.
    lay: Option<Rect>,
}

/// One of those a field offers, washed where it is `lit`.
fn offered(ui: &mut Ui, palette: &Palette, says: &str, lit: bool) -> Response {
    let fill = match lit {
        true => palette.wash,
        false => egui::Color32::TRANSPARENT,
    };
    let row = egui::Frame::new().fill(fill).corner_radius(4.0);
    let row = row.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Button::new(says).frame(false))
    });
    row.inner
}

/// Under `field`, which holds `text`, those of `choices` that match it, best first, from when it
/// takes the focus or the reader types: ↑ ↓ light one, and Enter or a press takes it into the
/// text. Whether one was taken, whose Enter then is no longer the field's.
pub(crate) fn offers(
    palette: &Palette,
    field: &Response,
    text: &mut String,
    choices: &[&str],
) -> bool {
    let (ctx, id) = (&field.ctx, field.id.with("offers"));
    let mut o: Offers = ctx.data(|d| d.get_temp(id).unwrap_or_default());
    let matches = match field.has_focus() || field.lost_focus() || o.lay.is_some() {
        true => rank(text, choices),
        false => Vec::new(),
    };
    let matches: Vec<&str> = (matches.iter().map(|(k, _)| choices[*k]))
        .filter(|c| c != text)
        .collect();
    let opens = field.gained_focus() || field.changed();
    if opens {
        o.lit = None;
    }
    // A press on one takes the focus off the field: they stay for the click.
    let pointer = ctx.input(|i| i.pointer.interact_pos());
    let held = field.has_focus() || o.lay.zip(pointer).is_some_and(|(r, p)| r.contains(p));
    let mut taken = None;
    if o.lay.is_some() && !matches.is_empty() {
        let [down, up, enter] = [Key::ArrowDown, Key::ArrowUp, Key::Enter]
            .map(|key| KEYS.pressed(ctx, keys::CHOICES, key));
        let n = matches.len();
        if field.has_focus() && down {
            o.lit = Some(o.lit.map_or(0, |k| (k + 1) % n));
        }
        if field.has_focus() && up {
            o.lit = Some(o.lit.map_or(n - 1, |k| (k + n - 1) % n));
        }
        if field.lost_focus() && enter {
            taken = o.lit.and_then(|k| matches.get(k).copied());
        }
    }
    // Which takes the focus off the field as well.
    let shut = o.lay.is_some() && KEYS.pressed(ctx, keys::CHOICES, Key::Escape);
    if shut {
        field.request_focus();
    }
    let wanted = (opens || o.lay.is_some()) && held && !shut;
    let shows = wanted && !matches.is_empty() && taken.is_none();
    let set = match (shows, o.lay.is_some()) {
        (true, false) => Some(true.into()),
        (false, true) => Some(false.into()),
        _ => None,
    };
    let shown = Popup::from_response(field)
        .id(id.with("popup"))
        .open_memory(set)
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .width(field.rect.width())
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, says) in matches.iter().enumerate() {
                let row = offered(ui, palette, says, Some(i) == o.lit);
                if row.hovered() {
                    o.lit = Some(i);
                }
                if row.clicked() {
                    taken = Some(says);
                }
            }
        });
    o.lay = shown.map(|shown| shown.response.rect);
    if let Some(says) = taken {
        *text = says.to_owned();
        o = Offers::default();
        Popup::close_id(ctx, id.with("popup"));
        field.request_focus();
    }
    ctx.data_mut(|d| d.insert_temp(id, o));
    taken.is_some()
}
