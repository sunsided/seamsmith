//! The editor's look: a calm dark palette with one warm accent.

use game_toolkit::prelude::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals,
};

/// The accent: warm amber, used for selection, focus and the seam overlay.
pub const ACCENT: Color32 = Color32::from_rgb(0xF2, 0xA6, 0x5A);

/// Window background behind the preview.
pub const CANVAS: Color32 = Color32::from_rgb(0x0E, 0x10, 0x14);

/// Side panel background.
pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x19, 0x1F);

/// Card and widget background.
pub const CARD: Color32 = Color32::from_rgb(0x1E, 0x22, 0x2A);

/// Secondary text.
pub const MUTED: Color32 = Color32::from_rgb(0x8A, 0x92, 0xA0);

/// egui's fonts, with the monospace font as the proportional family's last fallback: only it
/// has geometric shapes such as `●`, `◆` and `▦`, which otherwise draw as boxes.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let monospace = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    for name in monospace {
        if !proportional.contains(&name) {
            proportional.push(name);
        }
    }

    fonts
}

/// Seam score colours: good, borderline, bad.
pub const GOOD: Color32 = Color32::from_rgb(0x6F, 0xCF, 0x97);
/// See [`GOOD`].
pub const FAIR: Color32 = Color32::from_rgb(0xF2, 0xC9, 0x4C);
/// See [`GOOD`].
pub const BAD: Color32 = Color32::from_rgb(0xEB, 0x57, 0x57);

/// Install the fonts, palette, spacing and text sizes on `ctx`.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_visuals(visuals());
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.slider_width = 150.0;
        style.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(17.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(13.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(11.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(12.5, FontFamily::Monospace),
            ),
        ]
        .into();
    });
}

/// The dark visuals with rounded widgets and the accent on selection.
fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    let radius = CornerRadius::same(6);
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = CANVAS;
    v.faint_bg_color = CARD;
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x2A, 0x2F, 0x3A));
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;

    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
    }

    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x26, 0x2B, 0x35));
    v.widgets.inactive.weak_bg_fill = CARD;
    // Checkbox boxes and slider rails: a step lighter than the cards they sit on.
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x2E, 0x34, 0x40);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x28, 0x2D, 0x37);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.slider_trailing_fill = true;
    v
}

/// Colour of a seam score ratio: green near 1, amber, then red.
pub fn score_colour(ratio: f32) -> Color32 {
    if ratio < 1.25 {
        GOOD
    } else if ratio < 2.0 {
        FAIR
    } else {
        BAD
    }
}

#[cfg(test)]
mod tests {
    //! Font coverage of the UI's symbols.

    use super::*;

    /// Every symbol the panels draw has a glyph in the proportional font, so none shows as a
    /// box. Keep this list in step with the panels.
    #[test]
    fn ui_symbols_have_glyphs() {
        let ctx = egui::Context::default();
        apply(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        let font = FontId::new(13.5, FontFamily::Proportional);
        for c in "🗑⬇⬆○●➕◆🎲🔀🌐▦•—…".chars() {
            assert!(
                ctx.fonts_mut(|f| f.has_glyph(&font, c)),
                "no glyph for {c:?}"
            );
        }
    }
}
