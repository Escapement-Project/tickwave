//! The colours, type and line weight the graph draws with, all from the host.

use std::collections::BTreeMap;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontId, Visuals};
use escapement_tickwave_view::format::annotations::Colour;
use escapement_tickwave_view::overlay::{self, Overlay, TraceColour};
use escapement_tickwave_view::roles::{Dash, Host, rgb};

/// An overlaid row's key's swatches are at least this long, as the web view's.
pub(crate) const KEY_SWATCH: f32 = 18.0;
/// A provisional window's dash and the gap after it, in points: a track's outlines of its items,
/// and the decoded paint from them.
pub(crate) const PROVISIONAL_DASH: [f32; 2] = [3.0, 2.0];

/// Every colour, font, opacity and line weight the graph uses; it has none of its own. A host
/// starts from `from_visuals` and sets what its own tokens give.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Palette {
    /// The trace, and the DIO lanes' levels: None for the colour the recording stores
    /// (ANNOTATIONS.md, "The stored view") on the face `dark` names, else `ink`.
    pub trace: Option<Color32>,
    /// Whether the host's face is its dark one: a stored colour, the trace's or a role's, takes
    /// its night colour.
    pub dark: bool,
    /// The host's own look for each paint role, by the role's name: each field it gives over the
    /// recording's declaration (ANNOTATIONS.md, "Roles"), as a page's `--tickwave-role-<name>`
    /// tokens are. A weight or a dash past a declaration's bounds is left to the declaration.
    pub roles: BTreeMap<String, Host<Color32>>,
    /// The host's colour for each series an overlaid trace may name, by the series' name, as a
    /// page's `--series-<name>` tokens give them: over the trace's own colour (`overlay::colour`).
    pub series: BTreeMap<String, Color32>,
    /// The host's line patterns by token name, `--dash-overlay-2` and so on, as dash and gap
    /// lengths in points at a 2 point line: where it gives one, the neutral dash an overlaid trace
    /// takes by its place is the host's (`overlay::dash`), else the view's own.
    pub dashes: BTreeMap<String, Vec<f32>>,
    /// What the graph stands on, and the halo of a marker line and the ground under its label.
    pub surface: Color32,
    /// The ground of a panel's head, over `surface`.
    pub raised: Color32,
    /// Rules: the value marks and the time axis's ticks across the plot.
    pub hair: Color32,
    /// The anchor rule across a persistence view's rows.
    pub rule: Color32,
    /// A grip at rest, what the pointer drags: 3:1 or more against each ground it is drawn on.
    pub grip: Color32,
    /// Marker lines and labels.
    pub ink: Color32,
    /// Axis labels and lane names.
    pub ink_2: Color32,
    /// Where the instrument lost data, at `shade`.
    pub attention_fill: Color32,
    pub attention_ink: Color32,
    /// An error a decoder found: its mark, and its words.
    pub fault_fill: Color32,
    pub fault_ink: Color32,
    /// The stretch between the cursors.
    pub wash: Color32,
    /// What lies over the window behind a dialog, darker than either face: ink would brighten the
    /// dark one.
    pub backdrop: Color32,
    /// Figures: the axes', times, levels, counts, addresses. Digits of one width keep a figure that
    /// changes in place still.
    pub figures: FontId,
    /// Words: channels' names, notes, decoded items, lists and forms. Any font does, as the graph
    /// measures what it lays out.
    pub labels: FontId,
    /// A dialog's title.
    pub title: FontId,
    /// The opacity of a column that touches a loss, and of a flagged sample.
    pub pale: f32,
    /// The opacity of a column's band between its least and greatest value.
    pub fill: f32,
    /// The opacity of `attention_fill` over lost time.
    pub shade: f32,
    /// The opacity of a decoded part's fill in the colour of the role driving it, light enough
    /// that its value's text and its bits stay legible over it.
    pub part: f32,
    /// The trace's line and the DIO lanes' levels and edges, in points.
    pub line_weight: f32,
}

/// How much smaller than other words `Palette::small` is, and a scale's figures than the readings beside
/// a name.
pub(crate) const SMALLER: f32 = 1.5;

impl Palette {
    /// The heights of a line of labels, with room for a note's bracket under it, and of a row of
    /// figures.
    pub(crate) fn line_heights(&self, ctx: &egui::Context) -> (f32, f32) {
        let label = (self.labels.size + 4.0).ceil();
        (label, ctx.fonts_mut(|f| f.row_height(&self.figures)))
    }

    /// The labels' font for what is said under or beside other words.
    pub(crate) fn small(&self) -> FontId {
        let labels = &self.labels;
        FontId::new(labels.size - SMALLER, labels.family.clone())
    }

    /// A palette from the host's egui theme, as the web's elements fall back on the system's
    /// colours on a page without tokens: the trace and marker lines in the text colour, axis labels
    /// and lane names in the weak text colour, rules mixed from the text colour into the panel's,
    /// at 22 %, the anchor rule at 45 % and a grip at 75 %, a panel's head at 6 %, the cursors'
    /// stretch and lost time washed with the text colour, the attention colour from the theme's
    /// warning colour and an error's from its error colour; a dialog over black at 30 %, 50 % on a
    /// dark theme; figures and labels in the host's monospace font at 11 points and a dialog's
    /// title in its proportional one at 18; the web's opacities and its line weight, 1.5 points,
    /// and a decoded part's fill at 0.18, which the web does not draw. The trace takes the
    /// recording's stored colour where it has one, on the theme's face, and the host sets no role's
    /// look, series colour or line pattern.
    pub fn from_visuals(v: &Visuals) -> Self {
        let ink = v.text_color();
        Self {
            trace: None,
            dark: v.dark_mode,
            roles: BTreeMap::new(),
            series: BTreeMap::new(),
            dashes: BTreeMap::new(),
            surface: v.panel_fill,
            raised: mix(ink, v.panel_fill, 0.06),
            hair: mix(ink, v.panel_fill, 0.22),
            rule: mix(ink, v.panel_fill, 0.45),
            grip: mix(ink, v.panel_fill, 0.75),
            ink,
            ink_2: v.weak_text_color(),
            attention_fill: ink,
            attention_ink: v.warn_fg_color,
            fault_fill: v.error_fg_color,
            fault_ink: v.error_fg_color,
            wash: ink.gamma_multiply(0.12),
            backdrop: Color32::from_black_alpha(if v.dark_mode { 128 } else { 77 }),
            figures: FontId::monospace(11.0),
            labels: FontId::monospace(11.0),
            title: FontId::proportional(18.0),
            pale: 0.35,
            fill: 1.0,
            shade: 0.12,
            part: 0.18,
            line_weight: 1.5,
        }
    }

    /// `words` in the labels' font, the counts in them, their digits grouped by commas, in the
    /// figures'.
    pub(crate) fn counted(&self, words: &str, ink: Color32) -> LayoutJob {
        let mut job = LayoutJob::default();
        let bytes = words.as_bytes();
        let figure = |i: usize| {
            let digit =
                |j: Option<usize>| j.and_then(|j| bytes.get(j)).is_some_and(u8::is_ascii_digit);
            digit(Some(i)) || (bytes[i] == b',' && digit(i.checked_sub(1)) && digit(Some(i + 1)))
        };
        let mut from = 0;
        while from < bytes.len() {
            let kind = figure(from);
            let to = (from..bytes.len())
                .find(|&i| figure(i) != kind)
                .unwrap_or(bytes.len());
            let font = if kind { &self.figures } else { &self.labels };
            job.append(&words[from..to], 0.0, in_line(font, ink));
            from = to;
        }
        job
    }

    /// The trace's colour: the host's, else `stored` on the face `dark` names, else ink.
    pub(crate) fn trace_colour(&self, stored: Option<&Colour>) -> Color32 {
        let stored = stored.and_then(|c| rgb(if self.dark { &c.night } else { &c.day }));
        self.trace
            .or(stored.map(|[r, g, b]| Color32::from_rgb(r, g, b)))
            .unwrap_or(self.ink)
    }

    /// How trace `place` of overlay `o` draws, `trace` the colour a channel's row draws in: its
    /// colour (`overlay::colour`), this palette's for its series over its own; and its dash in line
    /// widths (`overlay::dash`), this palette's line patterns over the view's.
    pub(crate) fn overlay_look(
        &self,
        o: &Overlay,
        place: usize,
        trace: Color32,
    ) -> (Color32, Dash) {
        let t = &o.traces()[place];
        self.trace_look(t.series(), t.colour(), t.dash(), place, trace)
    }

    /// How a trace of `series`, with its own `colour` and `dash`, draws in place `place` of its row,
    /// `trace` the colour a channel's row draws in, as `overlay_look` gives an overlaid trace's: an
    /// overlaid trace's or a persistence view's.
    pub(crate) fn trace_look(
        &self,
        series: Option<&str>,
        colour: Option<&Colour>,
        dash: Option<&[f64]>,
        place: usize,
        trace: Color32,
    ) -> (Color32, Dash) {
        let series = series.and_then(|s| self.series.get(s)).copied();
        let colour = match overlay::colour(series, colour, place, self.dark) {
            TraceColour::Series(c) => c,
            TraceColour::Stored([r, g, b]) => Color32::from_rgb(r, g, b),
            TraceColour::Trace => trace,
            TraceColour::Ink2 => self.ink_2,
        };
        let token =
            |name: &str| (self.dashes.get(name)).map(|d| d.iter().map(|&x| f64::from(x)).collect());
        (colour, overlay::dash(dash, place, token))
    }

    /// The length of the key's swatch for trace `place` of overlay `o`: a whole period of its dash
    /// at this palette's line weight (`overlay::swatch_length`), at least `KEY_SWATCH`.
    pub(crate) fn swatch(&self, o: &Overlay, place: usize) -> f32 {
        let (_, dash) = self.overlay_look(o, place, self.ink);
        let weight = f64::from(self.line_weight);
        overlay::swatch_length(&dash, weight, f64::from(KEY_SWATCH)) as f32
    }
}

/// The Escapement Project's desktop face, as its apps draw the graph: the face's colours, the
/// figures in its figures role and the labels in its body role, and the rest as `from_visuals`
/// gives it, the opacities and the line weight the web's; its series colours, and the line patterns
/// an overlaid trace takes by its place. `dark` is a face whose page is darker than its ink. The
/// trace takes the recording's stored colour. The fonts are the ones
/// `escapement_tickwave_desktop::install` adds, which the host installs before drawing.
#[cfg(feature = "face")]
impl From<&escapement_tickwave_desktop::Face> for Palette {
    fn from(face: &escapement_tickwave_desktop::Face) -> Self {
        use escapement_tickwave_desktop::Role;
        use escapement_tickwave_desktop::tokens::{DASH_OVERLAY_2, DASH_OVERLAY_3, DASH_OVERLAY_4};
        use escapement_tickwave_view::overlay::NEUTRAL;
        let light = |c: Color32| egui::Rgba::from(c).intensity();
        let mut p = Self::from_visuals(&if light(face.page) < light(face.ink) {
            Visuals::dark()
        } else {
            Visuals::light()
        });
        p.surface = face.surface;
        p.raised = face.raised;
        p.hair = face.hair;
        p.rule = face.rule;
        p.grip = face.rule;
        p.ink = face.ink;
        p.ink_2 = face.ink_2;
        p.attention_fill = face.attention_fill;
        p.attention_ink = face.attention_ink;
        p.fault_fill = face.fault_fill;
        p.fault_ink = face.fault_ink;
        p.wash = face.wash();
        p.series = BTreeMap::from([
            ("verge".to_owned(), face.series_verge),
            ("nxp".to_owned(), face.series_nxp),
            ("context".to_owned(), face.series_context),
        ]);
        let patterns = [DASH_OVERLAY_2, DASH_OVERLAY_3, DASH_OVERLAY_4];
        p.dashes = (NEUTRAL.iter().zip(patterns))
            .map(|(n, d)| (n.token.to_owned(), d.to_vec()))
            .collect();
        p.figures = Role::Figures.font();
        p.labels = Role::Body.font();
        p.title = Role::Title.font();
        p
    }
}

/// `font` in `ink` for a line that has words and figures: their middles level, which puts the two
/// fonts on one baseline.
pub(crate) fn in_line(font: &FontId, ink: Color32) -> TextFormat {
    TextFormat {
        valign: Align::Center,
        ..TextFormat::simple(font.clone(), ink)
    }
}

/// `a` mixed into `b`, `a` making up `share` of it, as CSS's `color-mix(in srgb, ...)` does.
pub(crate) fn mix(a: Color32, b: Color32, share: f32) -> Color32 {
    let channel =
        |x: u8, y: u8| (f32::from(x) * share + f32::from(y) * (1.0 - share)).round() as u8;
    Color32::from_rgba_premultiplied(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
        channel(a.a(), b.a()),
    )
}

#[cfg(all(test, feature = "face"))]
mod tests {
    use egui::{Color32, FontFamily};
    use escapement_tickwave_desktop::{DAY, NIGHT, install};
    use escapement_tickwave_view::overlay::NEUTRAL;

    use super::Palette;

    /// The faces as `site/tokens.css` states them, read by hand: the day's surface and ink, the
    /// night's, and `--wash`, `color-mix(in srgb, var(--ink) 12%, transparent)`: the face's own ink
    /// at 12 % alpha, premultiplied as egui keeps colours. The opacities and line weight are the
    /// web's.
    #[test]
    fn a_face_gives_the_palette_its_colours_and_the_webs_opacities() {
        let (day, night) = (Palette::from(&DAY), Palette::from(&NIGHT));
        assert_eq!(day.surface, Color32::from_rgb(0xee, 0xf4, 0xf6));
        assert_eq!(day.ink, Color32::from_rgb(0x11, 0x17, 0x1d));
        assert_eq!(night.surface, Color32::from_rgb(0x15, 0x1b, 0x21));
        assert_eq!(night.ink, Color32::from_rgb(0xe6, 0xeb, 0xee));
        // The trace is left to a recording's stored colour, on the face's own.
        assert_eq!((day.trace, day.dark), (None, false));
        assert_eq!((night.trace, night.dark), (None, true));
        let wash = |ink: [u8; 3]| {
            let [r, g, b] = ink.map(|c| (f32::from(c) * 0.12).round() as u8);
            Color32::from_rgba_premultiplied(r, g, b, (255.0f32 * 0.12).round() as u8)
        };
        assert_eq!(day.wash, wash([0x11, 0x17, 0x1d]));
        assert_eq!(night.wash, wash([0xe6, 0xeb, 0xee]));
        for p in [&day, &night] {
            assert_eq!(
                (p.pale, p.fill, p.shade, p.line_weight),
                (0.35, 1.0, 0.12, 1.5)
            );
            assert_eq!(p.figures.size, 12.0);
            assert_eq!(
                p.figures.family,
                FontFamily::Name("MartianMono-SemiExpanded-Medium.ttf".into())
            );
            assert_eq!(p.labels.size, 14.0);
            assert_eq!(p.labels.family, FontFamily::Proportional);
        }
    }

    /// The digits of a count are in the figures' font, on the baseline of the words beside them.
    #[test]
    fn a_count_has_its_digits_in_the_figures_font_on_its_words_baseline() {
        let ctx = egui::Context::default();
        install(&ctx);
        // The fonts come with a context's next frame.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let p = Palette::from(&DAY);
        let job = p.counted("7,642 over", p.ink);
        let fonts: Vec<_> = (job.sections.iter())
            .map(|s| {
                (
                    &job.text[s.byte_range.start.0..s.byte_range.end.0],
                    &s.format.font_id,
                )
            })
            .collect();
        assert_eq!(fonts, [("7,642", &p.figures), (" over", &p.labels)]);
        let galley = ctx.fonts_mut(|f| f.layout_job(job));
        let glyphs = &galley.rows[0].glyphs;
        let (digit, letter) = (glyphs[0].pos.y, glyphs.last().unwrap().pos.y);
        assert!((digit - letter).abs() < 1.0, "{digit} and {letter}");
    }

    /// The series as `site/tokens.css` states them, read by hand; the face's line patterns are the
    /// view's own fallbacks, two copies of the design system's that must agree.
    #[test]
    fn a_face_gives_its_series_colours_and_the_overlay_patterns() {
        let (day, night) = (Palette::from(&DAY), Palette::from(&NIGHT));
        assert_eq!(day.series["verge"], Color32::from_rgb(0x0f, 0x8a, 0x6c));
        assert_eq!(day.series["nxp"], Color32::from_rgb(0x2a, 0x78, 0xd6));
        assert_eq!(night.series["verge"], Color32::from_rgb(0x1a, 0xa3, 0x84));
        assert_eq!(night.series["context"], Color32::from_rgb(0xaa, 0xb5, 0xbe));
        for p in [&day, &night] {
            assert_eq!(p.series.len(), 3);
            assert_eq!(p.dashes.len(), NEUTRAL.len());
            for n in &NEUTRAL {
                let given: Vec<f64> = p.dashes[n.token].iter().map(|&x| f64::from(x)).collect();
                assert_eq!(given, n.fallback, "{}", n.token);
            }
        }
    }

    /// The anchor rule takes the face's `rule`, the site's `--rule`, read by hand.
    #[test]
    fn a_face_gives_its_rule() {
        let (day, night) = (Palette::from(&DAY), Palette::from(&NIGHT));
        assert_eq!(day.rule, Color32::from_rgb(0x73, 0x86, 0x91));
        assert_eq!(night.rule, Color32::from_rgb(0x63, 0x6e, 0x79));
    }

    /// WCAG's contrast between two opaque colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let c = egui::Rgba::from(c);
            0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// WCAG 2.2's 1.4.11 asks 3:1 of a control's drawing: a grip lies on the names column, on the
    /// plot's ground, on a panel's head.
    #[test]
    fn a_grip_at_rest_stands_three_to_one_off_every_ground_it_lies_on() {
        // The day's rule on its page, worked from the published formula: 0.2274 and 0.7904.
        assert!((contrast(DAY.rule, DAY.page) - 3.03).abs() < 0.01);
        for face in [&DAY, &NIGHT] {
            let p = Palette::from(face);
            for on in [face.page, p.surface, p.raised] {
                assert!(contrast(p.grip, on) >= 3.0, "{:?} on {on:?}", p.grip);
            }
        }
        for v in [egui::Visuals::light(), egui::Visuals::dark()] {
            let p = Palette::from_visuals(&v);
            for on in [p.surface, p.raised] {
                assert!(contrast(p.grip, on) >= 3.0, "{:?} on {on:?}", p.grip);
            }
        }
    }

    /// What is behind a dialog goes darker, at night too, where the ink would light it.
    #[test]
    fn a_dialog_darkens_what_is_behind_it() {
        let stock = [egui::Visuals::light(), egui::Visuals::dark()];
        let stock = stock.map(|v| (Palette::from_visuals(&v), v.panel_fill));
        let faces = [&DAY, &NIGHT].map(|face| (Palette::from(face), face.page));
        for (p, page) in stock.into_iter().chain(faces) {
            let behind = page.blend(p.backdrop);
            for (now, was) in behind.to_array().into_iter().zip(page.to_array()).take(3) {
                let left = f32::from(now) / f32::from(was);
                let meant = if p.dark { 0.5 } else { 0.7 };
                assert!((left - meant).abs() < 0.06, "{page:?} to {behind:?}");
            }
        }
    }

    /// Without a face, on egui's stock themes, the rule is opaque and stands further from the
    /// panel than the hair does, toward the text colour.
    #[test]
    fn a_stock_theme_gives_an_opaque_rule_stronger_than_the_hair() {
        for v in [egui::Visuals::light(), egui::Visuals::dark()] {
            let p = Palette::from_visuals(&v);
            let apart = |c: Color32| (i16::from(c.r()) - i16::from(v.panel_fill.r())).abs();
            assert!(p.rule.is_opaque(), "{:?}", p.rule);
            assert_ne!(p.rule, p.hair);
            assert!(apart(p.rule) > apart(p.hair), "{:?} {:?}", p.rule, p.hair);
            assert!(apart(p.rule) < apart(v.text_color()), "{:?}", p.rule);
        }
    }
}
