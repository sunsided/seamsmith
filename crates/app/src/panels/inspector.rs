//! The right panel: parameters of the selected step, edited live.

use game_toolkit::prelude::egui::{self, RichText};
use seamsmith_core::Op;
use seamsmith_core::ops::{Delight, EdgeBlend, Offset, Quilt, SeamRepair};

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
    /// The stochastic mode is on.
    pub stochastic: bool,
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
    section(ui, "Preview");
    preview_settings(ui, &mut preview);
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
fn preview_settings(ui: &mut egui::Ui, preview: &mut PreviewSettings<'_>) {
    card(false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if preview.stochastic {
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
