//! The top bar: file menu, title, and the preview mode toolbar.

use game_toolkit::prelude::egui::{self, RichText};
use seamsmith_core::project::View;

use super::Action;
use crate::document::Document;
use crate::theme;

/// Draw the menu bar and toolbar, pushing file actions into `actions`. Returns whether the
/// view settings changed.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    recent: &[String],
    actions: &mut Vec<Action>,
) -> Option<View> {
    let mut view = doc.project.view.clone();
    egui::MenuBar::new().ui(ui, |ui| {
        file_menu(ui, recent, actions);
        ui.add_space(12.0);
        ui.label(RichText::new("seamsmith").strong().color(theme::ACCENT));
        let dirty = if doc.dirty { " •" } else { "" };
        ui.label(RichText::new(format!("{}{dirty}", doc.title())).color(theme::MUTED));

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            toolbar(ui, &mut view);
        });
    });

    (view != doc.project.view).then_some(view)
}

/// The File menu.
fn file_menu(ui: &mut egui::Ui, recent: &[String], actions: &mut Vec<Action>) {
    ui.menu_button("File", |ui| {
        item(
            ui,
            ("Open image…", "Ctrl+O"),
            Action::OpenImageDialog,
            actions,
        );
        item(
            ui,
            ("Open project…", "Ctrl+Shift+O"),
            Action::OpenProjectDialog,
            actions,
        );
        ui.menu_button("Open recent", |ui| recent_menu(ui, recent, actions));
        ui.separator();
        item(ui, ("Save project", "Ctrl+S"), Action::Save, actions);
        item(
            ui,
            ("Save project as…", "Ctrl+Shift+S"),
            Action::SaveAs,
            actions,
        );
        ui.separator();
        item(ui, ("Export PNG…", "Ctrl+E"), Action::ExportPng, actions);
        item(
            ui,
            ("Export stochastic bundle…", ""),
            Action::ExportBundle,
            actions,
        );
    });
}

/// One menu entry with its `(label, shortcut)`; pushes `action` and closes the menu on click.
fn item(
    ui: &mut egui::Ui,
    (label, shortcut): (&str, &str),
    action: Action,
    actions: &mut Vec<Action>,
) {
    if ui
        .add(egui::Button::new(label).shortcut_text(shortcut))
        .clicked()
    {
        actions.push(action);
        ui.close();
    }
}

/// Entries of the recent files list.
fn recent_menu(ui: &mut egui::Ui, recent: &[String], actions: &mut Vec<Action>) {
    if recent.is_empty() {
        ui.label(RichText::new("Nothing yet").color(theme::MUTED));
    }

    for entry in recent {
        let name = std::path::Path::new(entry)
            .file_name()
            .map_or(entry.clone(), |n| n.to_string_lossy().into_owned());
        if ui.button(name).on_hover_text(entry).clicked() {
            actions.push(Action::Open(entry.into()));
            ui.close();
        }
    }
}

/// Preview mode switch and its settings, laid out right to left.
fn toolbar(ui: &mut egui::Ui, view: &mut View) {
    if view.stochastic {
        ui.add(
            egui::Slider::new(&mut view.stochastic_scale, 1.0..=40.0)
                .logarithmic(true)
                .text("repeats"),
        );
    } else {
        ui.add(egui::Slider::new(&mut view.tiles, 1..=8).text("tiles"));
    }

    ui.separator();
    ui.selectable_value(&mut view.stochastic, true, "Stochastic")
        .on_hover_text(
            "Histogram-preserving hex tiling on the GPU, as the exported shader samples it",
        );
    ui.selectable_value(&mut view.stochastic, false, "Tiled")
        .on_hover_text("Plain repetition: every seam and repeat shows");
}
