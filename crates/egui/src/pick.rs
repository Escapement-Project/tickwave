//! A list of choices filtered as the reader types, ranked as the browser's lists rank theirs
//! (`present::rank`): the kinds a list shows, behind a button that opens it, and what can have a row
//! in the decoders' sheet, in place. A host shows one behind a button of its own with `pick`, which has
//! no field where the choices are few. The field, or that list, takes the focus as it opens, the
//! current choice lit and in sight; the arrows light another and Enter takes it. A button's list closes
//! on Escape or a press off it, and one of several choices at once stays open as each is taken.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Atom, AtomExt as _, Button, Color32, Id, InnerResponse, Key, Label, Popup,
    PopupCloseBehavior, Rect, Response, RichText, Role, Sense, Shape, TextEdit, TextFormat,
    TextStyle, TextWrapMode, Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, pos2,
    style::ScrollAnimation, vec2,
};
use escapement_tickwave_present::rank;
use escapement_tickwave_words::tr;

use crate::cells::cut_name;
use crate::icons::{self, Mark};
use crate::keyboard::keyboard_last;
use crate::keys::{self, KEYS};
use crate::modal::{button_width, words_font};
use crate::palette::Palette;

/// A choice in a filtered list: its words, whether it is ticked in a list of several choices at
/// once, words beside it, and what heads it and those after it.
#[non_exhaustive]
pub struct Choice<'a> {
    pub(crate) label: &'a str,
    /// The whole of what its words shorten: said in their place, shown on hover, and it finds the choice
    /// too.
    pub(crate) whole: Option<&'a str>,
    /// Drawn before its words, which then have their hint at the row's right end.
    pub(crate) mark: Option<Mark>,
    pub(crate) ticked: Option<bool>,
    pub(crate) hint: Option<&'a str>,
    /// The start of its hint finds it too.
    pub(crate) by_hint: bool,
    pub(crate) heading: Option<&'a str>,
}

impl<'a> Choice<'a> {
    /// A choice that says `label`, taken as the list closes.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            whole: None,
            mark: None,
            ticked: None,
            hint: None,
            by_hint: false,
            heading: None,
        }
    }

    /// A checkbox, ticked where `on`: a choice in a list of several choices at once.
    pub fn ticked(mut self, on: bool) -> Self {
        self.ticked = Some(on);
        self
    }

    /// Its name `whole`, where its label is a shorter one: a screen reader has that, the pointer shows it,
    /// and typing either finds the choice.
    pub fn whole(mut self, whole: &'a str) -> Self {
        self.whole = Some(whole).filter(|whole| *whole != self.label);
        self
    }

    /// Words beside the choice, in the secondary ink.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    /// What a screen reader has of it.
    fn said(&self) -> String {
        let name = self.whole.unwrap_or(self.label);
        match self.hint {
            Some(hint) => format!("{name}, {hint}"),
            None => name.to_owned(),
        }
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
/// How tall it gets before it scrolls.
pub(crate) const TALL: f32 = 280.0;
/// The most choices a button's list has without a field to type in.
const FEW: usize = 5;
/// The row of a choice with a mark: its height, and the room at its ends and between its parts.
const MARKED: f32 = 30.0;
const INSIDE: f32 = 8.0;
const GAP: f32 = 9.0;

/// What a filtered list shows and how it takes a choice.
#[non_exhaustive]
pub struct Pick<'a> {
    /// What it keeps between frames is kept under it.
    pub(crate) id: Id,
    /// The button's words, and the least width it keeps, so it holds its place as they change.
    pub(crate) text: RichText,
    pub(crate) width: f32,
    /// The most it takes, its words cut to that.
    pub(crate) most: f32,
    /// The field's hint, which names the list.
    pub(crate) name: &'a str,
    /// What the field shows while it is empty, where that isn't its `name`.
    pub(crate) such_as: Option<&'a str>,
    pub(crate) choices: &'a [Choice<'a>],
    /// The place of the current choice, lit as the list opens.
    pub(crate) current: Option<usize>,
    /// The list stays open as a choice is taken, for several at once.
    pub(crate) multi: bool,
    /// The most of its height, and whether it takes that whatever it holds.
    pub(crate) tall: (f32, bool),
    /// How far the choices reach past the field on either side.
    pub(crate) reach: f32,
    /// What the list says under its choices, where there is something; and where it has none, in
    /// place of what it says then.
    pub(crate) says: Option<&'a str>,
    /// The words of what stands under the list and can be pressed: what is typed finds these too, where
    /// no choice matches.
    pub(crate) under: &'a [&'a str],
}

/// What came of a filtered list in a frame.
#[derive(Default)]
pub(crate) struct Filtered {
    /// The place among the choices of the one taken.
    pub(crate) taken: Option<usize>,
    /// The place of what Enter takes among those `Pick::under` it, and whether it was pressed.
    pub(crate) under: Option<(usize, bool)>,
    /// How tall the choices are together.
    pub(crate) tall: f32,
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
            most: f32::INFINITY,
            name,
            such_as: None,
            choices,
            current: None,
            multi: false,
            tall: (TALL, false),
            reach: 0.0,
            says: None,
            under: &[],
        }
    }

    /// The least width the button keeps: as wide as the widest words it can say, it holds its
    /// place as they change.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The most width the button takes: words that need more are cut, as a channel's name is.
    pub fn most(mut self, most: f32) -> Self {
        self.most = most;
        self
    }

    /// The place of the current choice: the list opens with it lit and in sight, in place of its
    /// first.
    pub fn current(mut self, current: impl Into<Option<usize>>) -> Self {
        self.current = current.into();
        self
    }

    /// The list stays open as a choice is taken, for several at once.
    pub fn multi(mut self, multi: bool) -> Self {
        self.multi = multi;
        self
    }

    /// The choices that match what is `typed`, by their places, best first, and which of their
    /// characters do; then those that their whole name alone finds, and those that their hint does.
    fn matching(&self, typed: &str) -> Vec<(usize, Vec<u32>)> {
        let labels: Vec<&str> = self.choices.iter().map(|c| c.label).collect();
        let mut matching = rank(typed, &labels);
        if self.choices.iter().any(|c| c.whole.is_some()) {
            let wholes: Vec<&str> = (self.choices.iter())
                .map(|c| c.whole.unwrap_or(c.label))
                .collect();
            for (k, _) in rank(typed, &wholes) {
                if matching.iter().all(|(of, _)| *of != k) {
                    matching.push((k, vec![]));
                }
            }
        }
        let typed = typed.trim().to_lowercase();
        for (k, c) in self.choices.iter().enumerate() {
            let hint = c.hint.filter(|_| c.by_hint);
            if hint.is_some_and(|hint| hint.starts_with(&typed))
                && matching.iter().all(|(of, _)| *of != k)
            {
                matching.push((k, vec![]));
            }
        }
        matching
    }

    /// The best match for what is `typed` among those under the list, by its place.
    fn beneath(&self, typed: &str) -> Option<usize> {
        let ranked = (!typed.trim().is_empty()).then(|| rank(typed, self.under));
        ranked?.first().map(|(k, _)| *k)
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
/// choices that match what is typed there, best first; five choices or fewer have no field. A key that
/// shuts the list gives the button the focus back. The place among the choices of the one taken this
/// frame.
pub fn pick(ui: &mut Ui, palette: &Palette, p: &Pick<'_>) -> (Response, Option<usize>) {
    let (id, width, multi) = (p.id, p.width, p.multi);
    let said = p.text.text();
    let room = p.most - self::width(ui, &[String::new()]);
    let words = match button_width(ui, said) - button_width(ui, "") > room {
        true => {
            let (painter, font) = (ui.painter(), words_font(ui));
            WidgetText::from(cut_name(painter, said, &font, Color32::PLACEHOLDER, room).0)
        }
        false => p.text.clone().into(),
    };
    let words = (words, arrow(ui));
    let button = ui.add(Button::new(words).min_size(egui::vec2(width, 0.0)));
    let current = p.current.and_then(|k| p.choices.get(k));
    let whole = current.filter(|c| c.label == said).and_then(|c| c.whole);
    let name = whole.unwrap_or(said);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let button = match whole {
        Some(whole) => button.on_hover_text(whole),
        None => button,
    };
    let popup = id.with("popup");
    let was = Popup::is_id_open(ui.ctx(), popup);
    let opening = button.clicked() && !was;
    let mut taken = None;
    Popup::from_toggle_button_response(&button)
        .id(popup)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(WIDTH)
        .show(|ui| {
            // Named by the button that opened it, for assistive technology.
            taken = filtered(ui, palette, p, opening, Some(button.id)).taken;
        });
    if taken.is_some() && !multi {
        Popup::close_id(ui.ctx(), popup);
    }
    if was && !Popup::is_id_open(ui.ctx(), popup) && keyboard_last(ui.ctx()) {
        button.request_focus();
    }
    (button, taken)
}

/// The field and the choices that match what is typed there, best first: what `pick` opens, and
/// the list of what can have a row. Typed afresh, the field focused, where `opening`; named by `by`
/// where given, else by its hint.
pub(crate) fn filtered(
    ui: &mut Ui,
    palette: &Palette,
    p: &Pick<'_>,
    opening: bool,
    by: Option<Id>,
) -> Filtered {
    let mut took = Filtered::default();
    let mut t: Typed = ui.data_mut(|d| d.get_temp(p.id).unwrap_or_default());
    if opening {
        t = Typed::default();
    }
    // A button's list of a few is read at a glance.
    let searched = by.is_none() || p.multi || p.choices.len() > FEW;
    let field = match searched {
        true => search(ui, p, &mut t.text),
        false => keyed(ui, p.id),
    };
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
    let here = match searched {
        true => field.lost_focus(),
        false => field.has_focus(),
    };
    // The Enter that opened it takes none.
    let entered = enter && here && !opening;
    if entered {
        took.taken = shown.get(t.lit).map(|(c, _)| *c);
        field.request_focus();
        // What the focus goes to as the list shuts would be pressed by it in this frame.
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    }
    if shown.is_empty() {
        took.under = p.beneath(&t.text).map(|k| (k, entered));
    }
    // The pointer lights only what is in sight.
    let brings = opening || field.changed() || down || up;
    let (most, whole) = p.tall;
    let at = (ui.available_rect_before_wrap()).expand2(vec2(p.reach, 0.0));
    let mut under = ui.new_child(UiBuilder::new().max_rect(at));
    let pressed = egui::ScrollArea::vertical()
        .max_height(most)
        .show(&mut under, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if whole {
                ui.set_min_height(most);
            }
            let pressed = choices(ui, palette, p, &shown, (&mut t, brings));
            let none = shown.is_empty() && took.under.is_none();
            if let Some(says) = p.says.or(none.then_some(tr!("Nothing matches"))) {
                let words = RichText::new(says).color(palette.ink_2);
                in_line(ui).show(ui, |ui| ui.add(Label::new(words).wrap()));
            }
            pressed
        });
    took.taken = pressed.inner.or(took.taken);
    took.tall = under.min_rect().height();
    ui.allocate_space(vec2(ui.available_width(), took.tall));
    ui.data_mut(|d| d.insert_temp(p.id, t));
    took
}

/// The field that what is searched for is typed into.
fn search(ui: &mut Ui, p: &Pick<'_>, text: &mut String) -> Response {
    let field = ui.add(
        TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .hint_text(p.such_as.unwrap_or(p.name)),
    );
    if p.such_as.is_some() {
        (ui.ctx()).accesskit_node_builder(field.id, |node| node.set_label(p.name));
    }
    field
}

/// What has the focus, and with it the arrows and Enter, in a list of a few that has no field.
fn keyed(ui: &Ui, of: Id) -> Response {
    let at = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 0.0));
    let keys = ui.interact(at, of.with("keys"), Sense::focusable_noninteractive());
    keys.widget_info(|| WidgetInfo::new(Role::ListBox));
    if keys.has_focus() {
        let arrows = egui::EventFilter {
            vertical_arrows: true,
            ..egui::EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(keys.id, arrows));
    }
    keys
}

/// Those of the choices that are `shown`, by their places and with what matched of each, the lit one
/// brought into sight where `brings`. The place of the one pressed.
fn choices(
    ui: &mut Ui,
    palette: &Palette,
    p: &Pick<'_>,
    shown: &[(usize, Vec<u32>)],
    (t, brings): (&mut Typed, bool),
) -> Option<usize> {
    let mut pressed = None;
    let heads = t.text.trim().is_empty();
    for (i, (c, matched)) in shown.iter().enumerate() {
        let choice = &p.choices[*c];
        let top = ui.cursor().top();
        if let Some(heading) = choice.heading.filter(|_| heads) {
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
            pressed = Some(*c);
        }
    }
    pressed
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
    let r = match choice.mark {
        Some(mark) => with_mark(ui, palette, (choice, mark), matched, lit),
        None => in_words(ui, palette, choice, matched, lit),
    };
    match choice.whole {
        Some(whole) => r.on_hover_text(whole),
        None => r,
    }
}

/// `row`, of a choice without a mark.
fn in_words(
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
    // By its text the row's name would run the two together, or be the short one.
    if choice.ticked.is_none() && (choice.hint.is_some() || choice.whole.is_some()) {
        (row.inner).widget_info(|| WidgetInfo::labeled(Role::Button, true, choice.said()));
    }
    all_of(ui, row)
}

/// What `row` holds, answering beside it and in the room around it too.
fn all_of(ui: &Ui, row: InnerResponse<Response>) -> Response {
    let around = row.inner.id.with("around");
    row.inner | ui.interact(row.response.rect, around, Sense::CLICK)
}

/// `row`, of a choice with a `mark`: that first, then its words, and its hint as far right as there is
/// room for it.
fn with_mark(
    ui: &mut Ui,
    p: &Palette,
    (choice, mark): (&Choice<'_>, Mark),
    matched: &[u32],
    lit: bool,
) -> Response {
    let size = vec2(ui.available_width(), MARKED);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), choice.said()));
    if lit {
        ui.painter().rect_filled(rect, 6.0, p.wash);
    }
    let middle = rect.center().y;
    let at = pos2(rect.left() + INSIDE + icons::ROOM / 2.0, middle);
    icons::draw(ui.painter(), mark, at, p.ink_2);
    let font = words_font(ui);
    let left = at.x + icons::ROOM / 2.0 + GAP;
    let room = rect.right() - INSIDE - left;
    let mut words = letters(
        choice.label,
        matched,
        TextFormat::simple(font.clone(), p.ink),
    );
    words.wrap = TextWrapping::truncate_at_width(room);
    let words = ui.fonts_mut(|f| f.layout_job(words));
    let wide = words.size().x;
    let top = |tall: f32| middle - tall / 2.0;
    ui.painter()
        .galley(pos2(left, top(words.size().y)), words, p.ink);
    if let Some(hint) = choice.hint {
        let hint = RichText::new(hint).font(font).color(p.ink_2);
        let room = (room - wide - GAP).max(0.0);
        let cut = Some(TextWrapMode::Truncate);
        let hint = WidgetText::from(hint).into_galley(ui, cut, room, TextStyle::Body);
        let at = pos2(rect.right() - INSIDE - hint.size().x, top(hint.size().y));
        ui.painter().galley(at, hint, p.ink_2);
    }
    r
}

/// `words` in the format `plain`, the characters of them that `matched` underlined.
fn letters(words: &str, matched: &[u32], plain: TextFormat) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (k, ch) in words.chars().enumerate() {
        let mut f = plain.clone();
        if matched.contains(&(k as u32)) {
            f.underline = egui::Stroke::new(1.0, plain.color);
        }
        job.append(&ch.to_string(), 0.0, f);
    }
    job
}

/// A choice's words, the characters of them that matched underlined, and its hint after.
fn marked(palette: &Palette, choice: &Choice<'_>, matched: &[u32]) -> LayoutJob {
    let plain = TextFormat::simple(palette.labels.clone(), palette.ink);
    let mut job = letters(choice.label, matched, plain);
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
    all_of(ui, row)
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
