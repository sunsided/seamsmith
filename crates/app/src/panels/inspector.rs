//! The right panel: parameters of the selected step, edited live.

use game_toolkit::prelude::egui::{self, RichText};
use seamsmith_core::Op;
use seamsmith_core::material::MaterialSettings;
use seamsmith_core::ops::{Delight, EdgeBlend, Mix, Offset, Quilt, SeamRepair};
use seamsmith_core::project::{ModelView, PreviewMode, Projection, Shape};

use super::{card, section};
use crate::document::Document;
use crate::theme;

/// Preview-only settings the inspector also edits.
pub struct PreviewSettings<'a> {
    /// Stochastic blend sharpness.
    pub contrast: &'a mut f32,
    /// Draw tile boundaries in the tiled preview.
    pub show_seams: &'a mut bool,
    /// Split position of the before/after comparison, `None` when off.
    pub compare: &'a mut Option<f32>,
}

/// Draw the inspector for the shown node and the preview settings.
pub fn show(ui: &mut egui::Ui, doc: &mut Document, mut preview: PreviewSettings<'_>) {
    section(ui, "Step");
    if let Some(id) = doc.shown_node()
        && let Some(node) = doc.project.graph.get_mut(id)
    {
        let mut changed = false;
        card(false).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(node.op.label())
                    .heading()
                    .color(theme::ACCENT),
            );
            ui.label(
                RichText::new(node.op.description())
                    .small()
                    .color(theme::MUTED),
            );
            ui.add_space(6.0);
            changed = params(ui, &mut node.op);
        });

        if changed {
            doc.touch();
        }
    } else {
        ui.label(RichText::new("Nothing selected.").color(theme::MUTED));
    }

    ui.add_space(8.0);
    match doc.project.view.mode {
        PreviewMode::Model => {
            section(ui, "Material");
            shipped_note(ui, doc);
            if material(ui, &mut doc.project.material) {
                doc.touch();
            }

            ui.add_space(8.0);
            section(ui, "Model");
            if model(ui, &mut doc.project.view.model) {
                doc.dirty = true;
            }
        }
        mode => {
            section(ui, "Preview");
            preview_settings(ui, &mut preview, mode == PreviewMode::Stochastic);
        }
    }
}

/// Parameter widgets of `op`; returns whether any changed.
fn params(ui: &mut egui::Ui, op: &mut Op) -> bool {
    egui::Grid::new("params")
        .num_columns(2)
        .spacing([10.0, 8.0])
        .show(ui, |ui| match op {
            Op::Source(_) => {
                ui.label(
                    RichText::new("The loaded photo. Drop another image to swap it.")
                        .color(theme::MUTED),
                );
                false
            }
            Op::Offset(p) => offset(ui, p),
            Op::Delight(p) => delight(ui, p),
            Op::EdgeBlend(p) => edge_blend(ui, p),
            Op::Quilt(p) => quilt(ui, p),
            Op::SeamRepair(p) => seam_repair(ui, p),
            Op::Mix(p) => mix(ui, p),
        })
        .inner
}

/// A labelled grid row holding `widget`; returns whether it changed.
fn row(ui: &mut egui::Ui, label: &str, tip: &str, widget: impl egui::Widget) -> bool {
    ui.label(label).on_hover_text(tip);
    let changed = ui.add(widget).on_hover_text(tip).changed();
    ui.end_row();
    changed
}

/// A seed row with a dice button.
fn seed(ui: &mut egui::Ui, seed: &mut u64) -> bool {
    ui.label("Seed");
    let changed = ui
        .horizontal(|ui| {
            let mut changed = ui.add(egui::DragValue::new(seed)).changed();
            if ui.button("🎲").on_hover_text("New random seed").clicked() {
                *seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407)
                    >> 16;
                changed = true;
            }

            changed
        })
        .inner;
    ui.end_row();
    changed
}

/// Widgets for [`Offset`].
fn offset(ui: &mut egui::Ui, p: &mut Offset) -> bool {
    let x = row(
        ui,
        "Shift X",
        "Fraction of the width",
        egui::Slider::new(&mut p.x, 0.0..=1.0),
    );
    let y = row(
        ui,
        "Shift Y",
        "Fraction of the height",
        egui::Slider::new(&mut p.y, 0.0..=1.0),
    );
    x | y
}

/// Widgets for [`Delight`].
fn delight(ui: &mut egui::Ui, p: &mut Delight) -> bool {
    let r = row(
        ui,
        "Radius",
        "Lighting is structure larger than this fraction of the image",
        egui::Slider::new(&mut p.radius, 0.01..=0.5),
    );
    let s = row(
        ui,
        "Strength",
        "How much of the lighting to remove",
        egui::Slider::new(&mut p.strength, 0.0..=1.0),
    );
    r | s
}

/// Widgets for [`EdgeBlend`].
fn edge_blend(ui: &mut egui::Ui, p: &mut EdgeBlend) -> bool {
    let w = row(
        ui,
        "Width",
        "Fade width per side, as a fraction of the size",
        egui::Slider::new(&mut p.width, 0.02..=0.5),
    );
    let v = row(
        ui,
        "Keep contrast",
        "Variance-preserving blend instead of a washed-out average",
        egui::Checkbox::without_text(&mut p.preserve_variance),
    );
    w | v
}

/// Widgets for [`Quilt`].
fn quilt(ui: &mut egui::Ui, p: &mut Quilt) -> bool {
    let mut changed = row(
        ui,
        "Block",
        "Block side in pixels; cover the largest feature",
        egui::Slider::new(&mut p.block, 8..=256),
    );
    let max_overlap = (p.block / 2).max(1);
    p.overlap = p.overlap.min(max_overlap);
    changed |= row(
        ui,
        "Overlap",
        "Pixels shared by neighbouring blocks",
        egui::Slider::new(&mut p.overlap, 1..=max_overlap),
    );
    changed |= row(
        ui,
        "Tiles",
        "Blocks per axis; 0 keeps about the source size",
        egui::Slider::new(&mut p.tiles, 0..=32),
    );
    changed |= row(
        ui,
        "Variety",
        "Accept matches this much worse than the best",
        egui::Slider::new(&mut p.tolerance, 0.0..=1.0),
    );
    changed |= row(
        ui,
        "Candidates",
        "Source positions tried per block",
        egui::Slider::new(&mut p.candidates, 50..=20_000).logarithmic(true),
    );
    changed | seed(ui, &mut p.seed)
}

/// Widgets for [`SeamRepair`].
fn seam_repair(ui: &mut egui::Ui, p: &mut SeamRepair) -> bool {
    let s = row(
        ui,
        "Patch",
        "Patch side in pixels",
        egui::Slider::new(&mut p.patch, 12..=192),
    );
    let b = row(
        ui,
        "Band",
        "Half-width of the strip each patch must replace",
        egui::Slider::new(&mut p.band, 1..=24),
    );
    let c = row(
        ui,
        "Candidates",
        "Source positions tried per patch",
        egui::Slider::new(&mut p.candidates, 50..=20_000).logarithmic(true),
    );
    s | b | c | seed(ui, &mut p.seed)
}

/// Preview toggles: seam lines, compare split, stochastic contrast.
fn preview_settings(ui: &mut egui::Ui, preview: &mut PreviewSettings<'_>, stochastic: bool) {
    card(false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if stochastic {
            ui.add(egui::Slider::new(&mut *preview.contrast, 1.0..=8.0).text("blend sharpness"))
                .on_hover_text(
                    "Higher keeps more of each sample, at the cost of visible cell edges",
                );
            return;
        }

        ui.checkbox(&mut *preview.show_seams, "Show tile boundaries");
        let mut comparing = preview.compare.is_some();
        if ui.checkbox(&mut comparing, "Compare with source").changed() {
            *preview.compare = comparing.then_some(0.5);
        }

        if let Some(split) = preview.compare.as_mut() {
            ui.add(egui::Slider::new(split, 0.0..=1.0).text("split"));
        }
    });
}

/// Widgets for [`Mix`].
fn mix(ui: &mut egui::Ui, p: &mut Mix) -> bool {
    let f = row(
        ui,
        "Factor",
        "Weight of input B; by height, how far B's surface is raised",
        egui::Slider::new(&mut p.factor, 0.0..=1.0),
    );
    let h = row(
        ui,
        "By height",
        "B shows where its surface stands above A's: moss in gaps, sand between stones",
        egui::Checkbox::without_text(&mut p.by_height),
    );
    let v = if p.by_height {
        row(
            ui,
            "Softness",
            "Height range of the transition",
            egui::Slider::new(&mut p.softness, 0.0..=0.5),
        )
    } else {
        row(
            ui,
            "Keep contrast",
            "Variance-preserving blend instead of a washed-out average",
            egui::Checkbox::without_text(&mut p.preserve_variance),
        )
    };
    f | h | v
}

/// Which maps the sources bring along: those replace the derived ones, so the sliders for
/// them stop applying (bump then scales the shipped normals).
fn shipped_note(ui: &mut egui::Ui, doc: &Document) {
    let shipped: Vec<&str> = seamsmith_core::Channel::ALL
        .into_iter()
        .filter(|c| doc.sources.iter().any(|s| s.texture.maps.contains_key(c)))
        .map(seamsmith_core::Channel::label)
        .collect();
    let text = if shipped.is_empty() {
        "All maps derived from the colour.".to_owned()
    } else {
        format!(
            "Shipped maps used: {}. The rest are derived.",
            shipped.join(", ")
        )
    };
    ui.label(RichText::new(text).small().color(theme::MUTED));
}

/// Material map settings; returns whether any changed.
fn material(ui: &mut egui::Ui, m: &mut MaterialSettings) -> bool {
    card(false)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("material")
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| {
                    let mut changed = row(
                        ui,
                        "Bump",
                        "Normal map strength",
                        egui::Slider::new(&mut m.bump, 0.0..=20.0),
                    );
                    changed |= row(
                        ui,
                        "Invert height",
                        "Treat dark as high",
                        egui::Checkbox::without_text(&mut m.invert_height),
                    );
                    changed |= row(
                        ui,
                        "Rough (bright)",
                        "Roughness of the brightest texels",
                        egui::Slider::new(&mut m.roughness_bright, 0.0..=1.0),
                    );
                    changed |= row(
                        ui,
                        "Rough (dark)",
                        "Roughness of the darkest texels",
                        egui::Slider::new(&mut m.roughness_dark, 0.0..=1.0),
                    );
                    changed |= row(
                        ui,
                        "Metallic",
                        "Metalness everywhere",
                        egui::Slider::new(&mut m.metallic, 0.0..=1.0),
                    );
                    changed |= row(
                        ui,
                        "Occlusion",
                        "How dark low areas get",
                        egui::Slider::new(&mut m.occlusion, 0.0..=1.0),
                    );
                    changed |= row(
                        ui,
                        "Displacement",
                        "Move vertices by the height, relative to the model size",
                        egui::Slider::new(&mut m.displacement, 0.0..=0.3),
                    );
                    changed
                })
                .inner
        })
        .inner
}

/// Model settings; returns whether any changed.
fn model(ui: &mut egui::Ui, view: &mut ModelView) -> bool {
    card(false)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let before = view.clone();
            let shapes = [
                (
                    Shape::UvSphere,
                    "Sphere (UV)",
                    "Latitude/longitude: watch the poles pinch",
                ),
                (
                    Shape::CubeSphere,
                    "Sphere (no poles)",
                    "Inflated cube: even texel density, seams between faces",
                ),
                (Shape::Cube, "Cube", "The texture on each face"),
                (
                    Shape::Torus,
                    "Torus",
                    "Wraps continuously both ways: every seam shows",
                ),
                (Shape::Cylinder, "Cylinder", "Wraps around once"),
                (
                    Shape::Plane,
                    "Ground plane",
                    "Repetition and mipmaps towards the horizon",
                ),
            ];
            egui::ComboBox::from_label("Shape")
                .selected_text(
                    shapes
                        .iter()
                        .find(|s| s.0 == view.shape)
                        .map_or("", |s| s.1),
                )
                .show_ui(ui, |ui| {
                    for (shape, label, tip) in shapes {
                        ui.selectable_value(&mut view.shape, shape, label)
                            .on_hover_text(tip);
                    }
                });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut view.projection, Projection::Uv, "UV")
                    .on_hover_text("The model's own UVs: seams and poles show as in an asset");
                ui.selectable_value(&mut view.projection, Projection::Triplanar, "Triplanar")
                    .on_hover_text(
                        "Projected along three axes and blended by the normal: no seams, \
                         some ghosting where projections mix",
                    );
            });
            ui.checkbox(&mut view.auto_rotate, "Spin");
            ui.checkbox(&mut view.moving_light, "Orbiting lamp");
            ui.label(
                RichText::new("Drag to orbit, scroll to zoom, double-click to reset.")
                    .small()
                    .color(theme::MUTED),
            );
            *view != before
        })
        .inner
}
