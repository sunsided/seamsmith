//! The centre: the shown image repeated, with pan, zoom, tile lines and a before/after split.
//! In stochastic mode the GPU view draws underneath and this panel adds only the overlays.

use game_toolkit::prelude::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use seamsmith::metrics::{Edges, TextureSeams};
use seamsmith::project::PreviewMode;

use crate::theme;

/// Pan and zoom of the tiled view, plus overlay switches.
pub struct Preview {
    /// The shown image.
    pub texture: Option<egui::TextureHandle>,
    /// The first source, for the comparison split.
    pub source_texture: Option<egui::TextureHandle>,
    /// Points per image pixel; `None` fits the tiles to the panel.
    pub zoom: Option<f32>,
    /// Offset of the tiles' centre from the panel's, in points.
    pub pan: Vec2,
    /// Draw tile boundaries.
    pub show_seams: bool,
    /// Split of the before/after comparison, `0..=1` across the panel; `None` when off.
    pub compare: Option<f32>,
    /// Stochastic blend sharpness.
    pub contrast: f32,
    /// Stochastic view pan in texture repetitions.
    pub stochastic_pan: [f32; 2],
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            texture: None,
            source_texture: None,
            zoom: None,
            pan: Vec2::ZERO,
            show_seams: false,
            compare: None,
            contrast: 2.0,
            stochastic_pan: [0.0, 0.0],
        }
    }
}

/// What the panel reports back each frame.
pub struct Navigation {
    /// The panel in points.
    pub rect: Rect,
    /// Repeat count of the stochastic view after zooming.
    pub stochastic_scale: f32,
    /// Drag in points over the 3D view.
    pub orbit: Vec2,
    /// Multiplicative zoom over the 3D view; 1 for none.
    pub zoom: f32,
    /// Double-click: reset the view.
    pub reset: bool,
}

/// Everything the panel needs to know besides its own state.
pub struct Shown {
    /// Size of the shown image in pixels.
    pub size: Option<(usize, usize)>,
    /// Its seam scores.
    pub score: Option<TextureSeams>,
    /// Repetitions per axis in tiled mode.
    pub tiles: u32,
    /// What the panel shows.
    pub mode: PreviewMode,
    /// Repeat count of the stochastic view, changed by zooming.
    pub stochastic_scale: f32,
    /// The last error, shown instead of the image.
    pub error: Option<String>,
}

impl Preview {
    /// Draw the panel and report the rectangle and navigation for the GPU views.
    pub fn show(&mut self, ui: &mut egui::Ui, shown: &Shown) -> Navigation {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let mut nav = Navigation {
            rect,
            stochastic_scale: shown.stochastic_scale,
            orbit: Vec2::ZERO,
            zoom: 1.0,
            reset: response.double_clicked(),
        };

        if let Some(error) = &shown.error {
            centred_text(&painter, rect, error, theme::BAD);
        } else if shown.size.is_none() {
            centred_text(
                &painter,
                rect,
                "Drop an image here, or press Ctrl+O",
                theme::MUTED,
            );
        } else {
            match shown.mode {
                PreviewMode::Stochastic => {
                    self.navigate_stochastic(ui, &response, rect, &mut nav.stochastic_scale);
                }
                PreviewMode::Model => {
                    nav.orbit = response.drag_delta();
                    nav.zoom = scroll_zoom(ui, &response);
                }
                PreviewMode::Tiled => self.tiled(ui, &response, &painter, shown),
            }
        }

        if let Some(score) = shown.score.filter(|_| shown.error.is_none()) {
            badge(ui, rect, score);
        }

        if nav.reset {
            self.zoom = None;
            self.pan = Vec2::ZERO;
            self.stochastic_pan = [0.0, 0.0];
        }

        nav
    }

    /// Navigate and paint the tiled view.
    fn tiled(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        painter: &egui::Painter,
        shown: &Shown,
    ) {
        let (Some(texture), Some(size)) = (&self.texture, shown.size) else {
            return;
        };

        let texture = texture.id();
        let rect = response.rect;
        self.navigate_tiled(ui, response, rect, size, shown.tiles);
        self.paint_tiles(painter, rect, texture, size, shown.tiles);
    }

    /// Drag pans, scroll zooms around the pointer.
    fn navigate_tiled(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: Rect,
        size: (usize, usize),
        tiles: u32,
    ) {
        let fit = fit_zoom(rect, size, tiles);
        let zoom = self.zoom.unwrap_or(fit);
        self.pan += response.drag_delta();

        let factor = scroll_zoom(ui, response);
        if (factor - 1.0).abs() > f32::EPSILON {
            let new_zoom = (zoom * factor).clamp(fit * 0.05, 64.0);
            if let Some(pointer) = response.hover_pos() {
                let anchor = pointer - rect.center() - self.pan;
                self.pan -= anchor * (new_zoom / zoom - 1.0);
            }

            self.zoom = Some(new_zoom);
        }
    }

    /// Drag pans and scroll changes the repeat count of the stochastic view.
    fn navigate_stochastic(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: Rect,
        repeats: &mut f32,
    ) {
        let per_point = *repeats / rect.height().max(1.0);
        let drag = response.drag_delta();
        self.stochastic_pan[0] -= drag.x * per_point;
        self.stochastic_pan[1] -= drag.y * per_point;
        *repeats = (*repeats / scroll_zoom(ui, response)).clamp(0.5, 200.0);
    }

    /// Paint the tiles, the comparison split and the tile lines.
    fn paint_tiles(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        texture: egui::TextureId,
        size: (usize, usize),
        tiles: u32,
    ) {
        let zoom = self.zoom.unwrap_or_else(|| fit_zoom(rect, size, tiles));
        #[expect(
            clippy::cast_precision_loss,
            reason = "tile counts and image sizes are small"
        )]
        let (n, tile) = (tiles as f32, Vec2::new(size.0 as f32, size.1 as f32) * zoom);
        let area = Rect::from_center_size(rect.center() + self.pan, tile * n);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(n, n));
        painter.image(texture, area, uv, Color32::WHITE);

        if let (Some(split), Some(source)) = (self.compare, &self.source_texture) {
            let x = rect.left() + rect.width() * split;
            let left = Rect::from_min_max(rect.min, Pos2::new(x, rect.bottom()));
            painter
                .with_clip_rect(left)
                .image(source.id(), area, uv, Color32::WHITE);
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(2.0, theme::ACCENT),
            );
        }

        if self.show_seams {
            tile_lines(painter, area, tile, tiles);
        }
    }
}

/// Zoom that fits `tiles × tiles` copies of a `size` image into 90 % of `rect`.
fn fit_zoom(rect: Rect, size: (usize, usize), tiles: u32) -> f32 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "tile counts and image sizes are small"
    )]
    let (n, w, h) = (tiles.max(1) as f32, size.0 as f32, size.1 as f32);
    (rect.width() / (w * n)).min(rect.height() / (h * n)) * 0.9
}

/// Multiplicative zoom from the scroll wheel and pinch while hovered; 1 otherwise.
fn scroll_zoom(ui: &egui::Ui, response: &egui::Response) -> f32 {
    if !response.hovered() {
        return 1.0;
    }

    ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta.y * 0.002).exp())
}

/// Thin accent lines along the tile boundaries.
fn tile_lines(painter: &egui::Painter, area: Rect, tile: Vec2, tiles: u32) {
    let stroke = Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.6));
    for k in 1..tiles {
        #[expect(clippy::cast_precision_loss, reason = "small tile counts")]
        let k = k as f32;
        let x = area.left() + tile.x * k;
        let y = area.top() + tile.y * k;
        painter.line_segment(
            [Pos2::new(x, area.top()), Pos2::new(x, area.bottom())],
            stroke,
        );
        painter.line_segment(
            [Pos2::new(area.left(), y), Pos2::new(area.right(), y)],
            stroke,
        );
    }
}

/// `text` in the middle of `rect`.
fn centred_text(painter: &egui::Painter, rect: Rect, text: &str, colour: Color32) {
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(16.0),
        colour,
    );
}

/// The seam score badge in the top-left corner: the colour, and below it the worst map.
fn badge(ui: &egui::Ui, rect: Rect, seams: TextureSeams) {
    let at = rect.min + Vec2::splat(12.0);
    egui::Area::new(ui.scope_id().with("badge_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ui.ctx(), |ui| {
            super::card(false)
                .fill(theme::PANEL.gamma_multiply(0.92))
                .show(ui, |ui| {
                    badge_row(ui, "seam", seams.color.ratio(), seams.color.edges);
                    if let Some(map) = seams.worst_map {
                        badge_row(ui, map.channel.label(), map.ratio(), map.score.edges);
                    }
                });
        });
}

/// One line of the badge: a coloured dot, `name` and its ratio at the worse pair of `edges`.
fn badge_row(ui: &mut egui::Ui, name: &str, ratio: f32, edges: Edges) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("●").color(theme::score_colour(ratio)));
        ui.label(RichText::new(format!("{name} ×{ratio:.2}")).monospace());
    })
    .response
    .on_hover_text(format!(
        "Mean change across the {} wrap edges, the worse pair, relative to the mean change between neighbours elsewhere. 1.00 is invisible. The second line is the map with the worst seam.",
        edges.label()
    ));
}
