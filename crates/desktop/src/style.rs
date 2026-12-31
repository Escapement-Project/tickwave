//! Colour roles, spacing, and type by role, from the design tokens.

use std::sync::Arc;

use egui::epaint::text::{FontData, FontDefinitions, FontFamily};
use egui::{
    Color32, Context, CornerRadius, FontId, RichText, Shadow, Stroke, Style, TextStyle, Theme,
    Visuals,
};

use crate::tokens::{DAY, FOCUS_WIDTH, Face, NIGHT, WASH};

/// The colour roles of the face on show: day or night, as the window's theme is.
#[must_use]
pub fn face(ctx: &Context) -> &'static Face {
    match ctx.theme() {
        Theme::Light => &DAY,
        Theme::Dark => &NIGHT,
    }
}

/// The face that `style` is of, for what draws with a style alone.
#[must_use]
pub fn worn(style: &Style) -> &'static Face {
    match style.visuals.dark_mode {
        true => &NIGHT,
        false => &DAY,
    }
}

impl Face {
    /// The ink wash over what the pointer is on, to lay over any ground.
    #[must_use]
    pub fn wash(&self) -> Color32 {
        self.ink.gamma_multiply(WASH)
    }

    /// The wash laid over `ground`, as one opaque colour.
    #[must_use]
    pub fn washed(&self, ground: Color32) -> Color32 {
        mix(ground, self.ink, WASH)
    }
}

/// `over` at `amount` on `ground`, mixed in sRGB as the pages' `color-mix` does.
fn mix(ground: Color32, over: Color32, amount: f32) -> Color32 {
    let channel =
        |g: u8, o: u8| (f32::from(g) + (f32::from(o) - f32::from(g)) * amount).round() as u8;
    Color32::from_rgb(
        channel(ground.r(), over.r()),
        channel(ground.g(), over.g()),
        channel(ground.b(), over.b()),
    )
}

/// Spacing steps.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 16.0;
    pub const L: f32 = 24.0;
}

/// The corners of widgets, windows and menus, and of the focus ring.
pub const RADIUS: u8 = 2;

/// Text by what it does. Each is a named [`TextStyle`] once [`crate::install`] has run, so a face or size
/// changes here alone. egui panics drawing a style it doesn't have, so install before drawing one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// One word set large, such as a state the window is in.
    Display,
    /// A window's or a view's name.
    Title,
    Instruction,
    Action,
    /// Field names and tags.
    Label,
    /// Versions and counts set large.
    Tally,
    /// Figures that change in place: readings, timings, progress.
    Figures,
    Body,
    /// Serials, hashes, paths and log lines.
    Code,
}

impl Role {
    const ALL: [Role; 9] = [
        Role::Display,
        Role::Title,
        Role::Instruction,
        Role::Action,
        Role::Label,
        Role::Tally,
        Role::Figures,
        Role::Body,
        Role::Code,
    ];

    fn name(self) -> &'static str {
        match self {
            Role::Display => "display",
            Role::Title => "title",
            Role::Instruction => "instruction",
            Role::Action => "action",
            Role::Label => "label",
            Role::Tally => "tally",
            Role::Figures => "figures",
            Role::Body => "body",
            Role::Code => "code",
        }
    }

    /// The role's size and family. The families are the fonts [`crate::install`] adds.
    #[must_use]
    pub fn font(self) -> FontId {
        let (size, family) = match self {
            Role::Display => (52.0, Family::Display),
            Role::Title => (18.0, Family::Display),
            Role::Instruction => (18.0, Family::TextStrong),
            Role::Action => (15.0, Family::TextMedium),
            Role::Label => (12.5, Family::TextMedium),
            Role::Tally => (32.0, Family::Figures),
            Role::Figures => (12.0, Family::Figures),
            Role::Body => (14.0, Family::Text),
            Role::Code => (12.0, Family::Code),
        };
        FontId::new(size, family.family())
    }

    #[must_use]
    pub fn style(self) -> TextStyle {
        TextStyle::Name(self.name().into())
    }
}

/// `text` set in `role`.
pub fn text(role: Role, text: impl Into<String>) -> RichText {
    RichText::new(text).text_style(role.style())
}

/// The families the roles draw from, one per font file.
#[derive(Clone, Copy)]
enum Family {
    /// Saira, expanded, 500.
    Display,
    /// Hanken Grotesk 400.
    Text,
    /// Hanken Grotesk 500.
    TextMedium,
    /// Hanken Grotesk 600.
    TextStrong,
    /// Martian Mono, semi-expanded, 500.
    Figures,
    /// Martian Mono 500.
    Code,
}

impl Family {
    const ALL: [Family; 6] = [
        Family::Display,
        Family::Text,
        Family::TextMedium,
        Family::TextStrong,
        Family::Figures,
        Family::Code,
    ];

    /// The file under `fonts/`, by the name `tokens::FONTS` gives it, and its bytes.
    fn source(self) -> (&'static str, &'static [u8]) {
        macro_rules! font {
            ($file:literal) => {
                ($file, include_bytes!(concat!("../fonts/", $file)))
            };
        }
        match self {
            Family::Display => font!("Saira-Expanded-Medium.ttf"),
            Family::Text => font!("HankenGrotesk-Regular.ttf"),
            Family::TextMedium => font!("HankenGrotesk-Medium.ttf"),
            Family::TextStrong => font!("HankenGrotesk-SemiBold.ttf"),
            Family::Figures => font!("MartianMono-SemiExpanded-Medium.ttf"),
            Family::Code => font!("MartianMono-Medium.ttf"),
        }
    }

    fn file(self) -> &'static str {
        self.source().0
    }

    /// Whether the family's font draws ← → ↑ ↓: Hanken Grotesk has ← and → but not ↑ or ↓.
    fn has_arrows(self) -> bool {
        match self {
            Family::Text | Family::TextMedium | Family::TextStrong => false,
            Family::Display | Family::Figures | Family::Code => true,
        }
    }

    fn family(self) -> FontFamily {
        match self {
            Family::Text => FontFamily::Proportional,
            Family::Code => FontFamily::Monospace,
            _ => FontFamily::Name(self.file().into()),
        }
    }
}

/// The licences of the fonts above, for an About view and the distribution.
pub const FONT_LICENCES: &[(&str, &str)] = &[
    (
        "Saira Expanded Medium",
        include_str!("../fonts/saira-OFL.txt"),
    ),
    (
        "Hanken Grotesk Regular, Medium and SemiBold",
        include_str!("../fonts/hanken-grotesk-OFL.txt"),
    ),
    (
        "Martian Mono Medium and SemiExpanded Medium",
        include_str!("../fonts/martian-mono-OFL.txt"),
    ),
];

/// The arrows the apps name keys with, in their hints, tooltips and menus.
#[cfg(test)]
const ARROWS: &str = "←→↑↓";

/// Every font in front of egui's own, which stay as fallbacks for any glyph they lack. Text egui
/// draws on its own, in a tooltip, a text edit or `Monospace`, is in the design's fonts too. A
/// family whose font lacks an arrow takes Martian Mono's next, ahead of egui's fonts, which lack
/// ↑ and ↓ too.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for family in Family::ALL {
        fonts.font_data.insert(
            family.file().to_owned(),
            Arc::new(FontData::from_static(family.source().1)),
        );
        let mut list = vec![family.file().to_owned()];
        if !family.has_arrows() {
            list.push(Family::Code.file().to_owned());
        }
        match family.family() {
            named @ FontFamily::Name(_) => {
                list.extend(fallbacks.iter().cloned());
                fonts.families.insert(named, list);
            }
            builtin => {
                let builtins = fonts.families.entry(builtin).or_default();
                builtins.splice(0..0, list);
            }
        }
    }
    fonts
}

/// `crate::install`, but for the turn between the faces.
pub(crate) fn install(ctx: &Context) {
    ctx.set_fonts(fonts());
    ctx.add_plugin(LastInput::default());
    for (theme, face) in [(Theme::Light, &DAY), (Theme::Dark, &NIGHT)] {
        ctx.style_mut_of(theme, |style| {
            for role in Role::ALL {
                style.text_styles.insert(role.style(), role.font());
            }
            style.text_styles.insert(TextStyle::Body, Role::Body.font());
            style
                .text_styles
                .insert(TextStyle::Button, Role::Action.font());
            style
                .text_styles
                .insert(TextStyle::Monospace, Role::Code.font());
            style.text_styles.insert(
                TextStyle::Heading,
                FontId::new(16.0, Family::Display.family()),
            );
            style.drag_value_text_style = Role::Figures.style();
            style.spacing.item_spacing = egui::vec2(space::S, space::S);
            style.spacing.button_padding = egui::vec2(space::M, space::S);
            style.visuals = visuals(theme, face);
        });
    }
}

fn visuals(theme: Theme, face: &Face) -> Visuals {
    let mut visuals = match theme {
        Theme::Light => Visuals::light(),
        Theme::Dark => Visuals::dark(),
    };
    let radius = CornerRadius::same(RADIUS);
    visuals.panel_fill = face.page;
    visuals.window_fill = face.raised;
    visuals.extreme_bg_color = face.sunken;
    visuals.text_edit_bg_color = Some(face.sunken);
    visuals.code_bg_color = face.sunken;
    visuals.faint_bg_color = face.surface;
    visuals.window_corner_radius = radius;
    visuals.menu_corner_radius = radius;
    visuals.window_shadow = Shadow::NONE;
    visuals.popup_shadow = Shadow::NONE;
    visuals.window_stroke = Stroke::new(1.0, face.rule);
    // Selected: an ink fill with page text, for chosen buttons and selected text alike.
    visuals.selection.bg_fill = face.ink;
    visuals.selection.stroke = Stroke::new(FOCUS_WIDTH, face.page);
    visuals.text_cursor.stroke = Stroke::new(FOCUS_WIDTH, face.ink);
    visuals.hyperlink_color = face.ink;
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(face.ink_2);
    visuals.warn_fg_color = face.attention_ink;
    visuals.error_fg_color = face.fault_ink;
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = radius;
        widget.expansion = 0.0;
        widget.fg_stroke = Stroke::new(1.0, face.ink);
        widget.bg_stroke = Stroke::new(1.0, face.rule);
    }
    // Disabled widgets fade towards this.
    visuals.widgets.noninteractive.weak_bg_fill = face.page;
    visuals.widgets.noninteractive.bg_fill = face.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, face.hair);
    // Buttons are an outline over their ground, and the wash over it under the pointer. The
    // focus ring is drawn over everything by `focus_ring`.
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_fill = face.raised;
    for widget in [
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.weak_bg_fill = face.wash();
        widget.bg_fill = face.washed(face.raised);
    }
    visuals
}

/// Whether the last input was a pointer press rather than a key press or an AccessKit action:
/// what the focus ring follows. Read from each frame's input before any widget takes from it.
///
/// The renderer's keys hint follows the same rule through its own copy, `LastInput` in
/// crates/egui/src/keyboard.rs, as egui doesn't depend on this crate: change the two together.
/// The text edit exception is the ring's alone, in [`focus_ring`].
#[derive(Default)]
struct LastInput {
    pointer: bool,
}

impl egui::plugin::Plugin for LastInput {
    fn debug_name(&self) -> &'static str {
        "escapement last input"
    }

    fn input_hook(&mut self, _: &Context, input: &mut egui::RawInput) {
        for event in &input.events {
            match event {
                egui::Event::Key { pressed: true, .. } | egui::Event::AccessKitActionRequest(_) => {
                    self.pointer = false;
                }
                egui::Event::PointerButton { pressed: true, .. } => self.pointer = true,
                _ => {}
            }
        }
    }
}

/// The focus ring: [`FOCUS_WIDTH`] of ink just outside the widget with keyboard focus, drawn
/// after everything on its layer so that no fill covers it, as a page's `:focus-visible` has it:
/// shown after a key press or an AccessKit action, hidden after a pointer press, whichever frame
/// the focus moved in. A focused text edit has it whatever the last input was, as a page's text
/// input does. Call it once a frame, last.
pub fn focus_ring(ctx: &Context) {
    if !rings(ctx) && !ctx.text_edit_focused() {
        return;
    }
    let Some(id) = ctx.memory(egui::Memory::focused) else {
        return;
    };
    // `read_response` would take the focus off a widget in the frame of a press elsewhere, which may
    // be the one that gave it the focus.
    let widget = ctx.viewport(|v| {
        let now = v.this_pass.widgets.get(id);
        now.or_else(|| v.prev_pass.widgets.get(id)).copied()
    });
    let Some(widget) = widget else {
        return;
    };
    // A widget part scrolled out of sight keeps the ring to the part on show.
    let clip = if widget.interact_rect == widget.rect {
        widget.rect.expand(2.0 * FOCUS_WIDTH)
    } else {
        widget.interact_rect
    };
    let painter = ctx.layer_painter(widget.layer_id).with_clip_rect(clip);
    ring(&painter, widget.rect, face(ctx));
}

/// Whether the last input was one that shows the ring.
pub(crate) fn rings(ctx: &Context) -> bool {
    let pointer = ctx.with_plugin(|last: &mut LastInput| last.pointer);
    if pointer.is_none() {
        // A host that called no `install`: from the next frame on.
        ctx.add_plugin(LastInput::default());
    }
    !pointer.unwrap_or(false)
}

/// The ring round `rect`, in `face`.
pub(crate) fn ring(painter: &egui::Painter, rect: egui::Rect, face: &Face) {
    painter.rect_stroke(
        rect.expand(FOCUS_WIDTH),
        CornerRadius::same(RADIUS),
        Stroke::new(FOCUS_WIDTH, face.ink),
        egui::StrokeKind::Outside,
    );
}

/// WCAG contrast ratio between two colours.
#[cfg(test)]
#[must_use]
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn luminance(c: Color32) -> f32 {
        let channel = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }
    let (la, lb) = (luminance(a), luminance(b));
    let (light, dark) = if la > lb { (la, lb) } else { (lb, la) };
    (light + 0.05) / (dark + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_font_is_one_the_tokens_name() {
        for family in Family::ALL {
            assert!(
                crate::tokens::FONTS
                    .iter()
                    .any(|(_, file)| *file == family.file()),
                "{} is not in tokens::FONTS",
                family.file()
            );
        }
    }

    /// Each font draws the arrows as `has_arrows` says, read from the font alone; egui's own
    /// proportional fonts lack them, so a family takes Martian Mono's after its own.
    #[test]
    fn each_font_has_the_arrows_it_is_said_to() {
        use egui::epaint::text::{Fonts, TextOptions};
        let alone = |name: &str, data: Arc<FontData>| {
            let mut defs = FontDefinitions::empty();
            defs.font_data.insert(name.to_owned(), data);
            defs.families
                .insert(FontFamily::Proportional, vec![name.to_owned()]);
            let mut fonts = Fonts::new(TextOptions::default(), defs);
            fonts.has_glyphs(&FontId::proportional(12.0), ARROWS)
        };
        for family in Family::ALL {
            let data = Arc::new(FontData::from_static(family.source().1));
            assert_eq!(
                alone(family.file(), data),
                family.has_arrows(),
                "{}",
                family.file()
            );
        }
        let egui = FontDefinitions::default();
        for name in &egui.families[&FontFamily::Proportional] {
            let data = Arc::clone(&egui.font_data[name]);
            assert!(!alone(name, data), "egui's {name} draws the arrows");
        }
    }

    /// A family whose font lacks an arrow has Martian Mono Medium next, ahead of egui's own fonts,
    /// so a glyph both have draws in the design's font; a family with the arrows keeps its own
    /// fallbacks.
    #[test]
    fn martian_mono_comes_right_after_a_font_without_the_arrows() {
        let fonts = fonts();
        for family in Family::ALL {
            let list = &fonts.families[&family.family()];
            assert_eq!(list[0], family.file());
            let next = list[1] == Family::Code.file();
            assert_eq!(next, !family.has_arrows(), "{}: {list:?}", family.file());
        }
    }

    /// Once the face is installed, every text style and role draws the four arrows.
    #[test]
    fn every_style_the_face_installs_draws_the_arrows() {
        let ctx = Context::default();
        install(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let style = ctx.global_style();
        for (name, font) in &style.text_styles {
            let drawn = ctx.fonts_mut(|f| f.has_glyphs(font, ARROWS));
            assert!(drawn, "{name:?}, in {font:?}, lacks an arrow");
        }
        for role in Role::ALL {
            assert!(
                ctx.fonts_mut(|f| f.has_glyphs(&role.font(), ARROWS)),
                "{role:?}"
            );
        }
    }

    #[test]
    fn the_wash_mixes_ink_into_its_ground() {
        // 12 % of the way from the day's raised white to its ink, channel by channel.
        assert_eq!(DAY.washed(DAY.raised), Color32::from_rgb(0xe2, 0xe3, 0xe4));
        assert_eq!(DAY.washed(DAY.ink), DAY.ink);
    }
}
