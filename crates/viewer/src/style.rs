use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke,
    TextStyle, Theme,
};
use escapement_tickwave_egui::Palette;

#[path = "../../egui/host/tokens.rs"]
mod tokens;

const RADIUS: CornerRadius = CornerRadius::same(2);
const FOCUS_WIDTH: f32 = 2.0;

pub fn install(ctx: &egui::Context) -> Result<[Palette; 2], String> {
    let mut fonts = FontDefinitions::default();
    let mut family = |name: &str, bytes: &'static [u8], fallback: FontFamily| {
        fonts
            .font_data
            .insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
        let mut names = fonts.families[&fallback].clone();
        names.insert(0, name.to_string());
        let family = FontFamily::Name(name.into());
        fonts.families.insert(family.clone(), names);
        family
    };
    macro_rules! font {
        ($name:literal, $fallback:ident) => {
            family(
                $name,
                include_bytes!(concat!("../fonts/", $name, ".ttf")),
                FontFamily::$fallback,
            )
        };
    }
    let body = font!("HankenGrotesk-Regular", Proportional);
    let button = font!("HankenGrotesk-Medium", Proportional);
    let heading = font!("Saira-Expanded-Medium", Proportional);
    let figures = font!("MartianMono-SemiExpanded-Medium", Monospace);
    let labels = font!("MartianMono-Medium", Monospace);
    ctx.set_fonts(fonts);

    let install_face = |night| {
        let mut face = tokens::face(night)?;
        let get = tokens::colours(night)?;
        let raised = get("--raised")?;
        let sunken = get("--sunken")?;
        let rule = get("--rule")?;
        let fault = get("--fault-ink")?;
        let mut visuals = tokens::visuals(&face);
        let p = &mut face.palette;
        p.figures = FontId::new(12.0, figures.clone());
        p.labels = FontId::new(12.0, labels.clone());
        visuals.window_fill = raised;
        visuals.extreme_bg_color = sunken;
        visuals.faint_bg_color = p.surface;
        visuals.window_corner_radius = RADIUS;
        visuals.menu_corner_radius = RADIUS;
        visuals.window_shadow = Shadow::NONE;
        visuals.popup_shadow = Shadow::NONE;
        visuals.window_stroke = Stroke::new(1.0, rule);
        visuals.selection.bg_fill = p.ink;
        visuals.selection.stroke = Stroke::new(FOCUS_WIDTH, face.page);
        visuals.override_text_color = None;
        visuals.weak_text_color = Some(p.ink_2);
        visuals.warn_fg_color = p.attention_ink;
        visuals.error_fg_color = fault;

        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = RADIUS;
            widget.expansion = 0.0;
            widget.fg_stroke = Stroke::new(1.0, p.ink);
            widget.bg_stroke = Stroke::new(1.0, rule);
        }
        visuals.widgets.noninteractive.bg_fill = p.surface;
        visuals.widgets.noninteractive.weak_bg_fill = face.page;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.hair);
        visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        visuals.widgets.inactive.bg_fill = raised;
        for widget in [
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.weak_bg_fill = p.wash;
            widget.bg_fill = raised.blend(p.wash);
        }

        let theme = if night { Theme::Dark } else { Theme::Light };
        ctx.style_mut_of(theme, |style| {
            style
                .text_styles
                .insert(TextStyle::Body, FontId::new(14.0, body.clone()));
            style
                .text_styles
                .insert(TextStyle::Button, FontId::new(15.0, button.clone()));
            style
                .text_styles
                .insert(TextStyle::Heading, FontId::new(18.0, heading.clone()));
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(16.0, 8.0);
            style.visuals = visuals;
        });
        Ok::<Palette, String>(face.palette)
    };

    Ok([install_face(false)?, install_face(true)?])
}

pub fn focus_ring(ctx: &egui::Context, ink: Color32) {
    let Some(response) = ctx
        .memory(egui::Memory::focused)
        .and_then(|id| ctx.read_response(id))
    else {
        return;
    };
    let ring = response.rect.expand(FOCUS_WIDTH);
    let clip = if response.interact_rect == response.rect {
        ring.expand(FOCUS_WIDTH)
    } else {
        response.interact_rect
    };
    ctx.layer_painter(response.layer_id)
        .with_clip_rect(clip)
        .rect_stroke(
            ring,
            RADIUS,
            Stroke::new(FOCUS_WIDTH, ink),
            egui::StrokeKind::Outside,
        );
}
