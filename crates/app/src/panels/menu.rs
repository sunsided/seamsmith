//! The top bar: file menu, title, and the preview mode toolbar.

use std::path::{Path, PathBuf};

use game_toolkit::prelude::egui::{self, RichText};
use seamsmith_core::project::{PreviewMode, View};

use super::Action;
use crate::document::Document;
use crate::theme;

/// Draw the menu bar and toolbar, pushing file actions into `actions`. `show_graph` is the
/// node editor's visibility. Returns the new view settings if they changed.
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    recent: &[String],
    show_graph: &mut bool,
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
            ui.separator();
            ui.toggle_value(show_graph, "🔀 Graph")
                .on_hover_text("Show the node editor");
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
        ui.menu_button("Examples", |ui| examples_menu(ui, actions));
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
        item(
            ui,
            ("Export material maps…", ""),
            Action::ExportMaps,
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

/// The bundled example projects, grouped by collection.
fn examples_menu(ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let collections = examples();
    if collections.is_empty() {
        ui.label(RichText::new("No examples found").color(theme::MUTED));
    }

    for (collection, projects) in collections {
        ui.label(RichText::new(collection).small().color(theme::MUTED));
        for (name, path) in projects {
            if ui.button(name).clicked() {
                actions.push(Action::Open(path));
                ui.close();
            }
        }
    }
}

/// The example projects bundled with the repository: per collection folder (`forest`), the
/// `<name>/<name>.nova` projects in it, sorted by name.
fn examples() -> Vec<(String, Vec<(String, PathBuf)>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut collections: Vec<(String, Vec<(String, PathBuf)>)> = sorted_dirs(&root)
        .into_iter()
        .map(|dir| {
            let projects = sorted_dirs(&dir)
                .into_iter()
                .filter_map(|example| {
                    let name = example.file_name()?.to_string_lossy().into_owned();
                    let project = example.join(format!("{name}.nova"));
                    project.is_file().then_some((name, project))
                })
                .collect();
            (dir_name(&dir), projects)
        })
        .collect();
    collections.retain(|(_, projects): &(String, Vec<_>)| !projects.is_empty());
    collections
}

/// The subdirectories of `dir`, sorted; empty if it cannot be read.
fn sorted_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs
}

/// The last component of `dir`.
fn dir_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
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
    match view.mode {
        PreviewMode::Tiled => {
            ui.add(egui::Slider::new(&mut view.tiles, 1..=8).text("tiles"));
        }
        PreviewMode::Stochastic => {
            ui.add(
                egui::Slider::new(&mut view.stochastic_scale, 1.0..=40.0)
                    .logarithmic(true)
                    .text("repeats"),
            );
        }
        PreviewMode::Model => {
            ui.add(
                egui::Slider::new(&mut view.model.repeat, 0.25..=8.0)
                    .logarithmic(true)
                    .text("repeats"),
            );
        }
    }

    ui.separator();
    ui.selectable_value(&mut view.mode, PreviewMode::Model, "🌐 3D")
        .on_hover_text("The texture as a lit material on a model, with bump and surface maps");
    ui.selectable_value(&mut view.mode, PreviewMode::Stochastic, "🎲 Stochastic")
        .on_hover_text(
            "Histogram-preserving hex tiling on the GPU, as the exported shader samples it",
        );
    ui.selectable_value(&mut view.mode, PreviewMode::Tiled, "▦ Tiled")
        .on_hover_text("Plain repetition: every seam and repeat shows");
}
