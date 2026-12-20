//! The frame's panel layout, keyboard shortcuts and file drops.

use std::path::PathBuf;

use game_toolkit::prelude::egui::{self, Key, KeyboardShortcut, Modifiers};
use seamsmith_core::project::PreviewMode;

use super::Output;
use crate::document::Document;
use crate::panels::inspector::PreviewSettings;
use crate::panels::nodes::NodeEditor;
use crate::panels::preview::{Navigation, Preview, Shown};
use crate::panels::status::Status;
use crate::panels::{self, Action};
use crate::settings::Settings;
use crate::theme;

/// Everything the panels read or edit in one frame.
pub struct Panels<'a> {
    /// The document.
    pub doc: &'a mut Document,
    /// Tiled/stochastic preview state.
    pub preview: &'a mut Preview,
    /// The node editor.
    pub nodes: &'a mut NodeEditor,
    /// Whether the node editor is open.
    pub show_graph: &'a mut bool,
    /// Recent files.
    pub settings: &'a Settings,
    /// The latest evaluation result.
    pub result: &'a Output,
    /// The status bar contents.
    pub status: &'a Status<'a>,
    /// Actions the panels ask for.
    pub actions: &'a mut Vec<Action>,
}

/// Lay out all panels around the preview; returns the preview's navigation.
pub fn layout(root: &mut egui::Ui, p: &mut Panels<'_>) -> Navigation {
    let bar = egui::Frame::new()
        .fill(theme::PANEL)
        .inner_margin(egui::Margin::symmetric(10, 6));
    egui::Panel::top("menu").frame(bar).show(root, |ui| {
        if let Some(view) =
            panels::menu::show(ui, p.doc, &p.settings.recent, p.show_graph, p.actions)
        {
            p.doc.project.view = view;
            p.doc.dirty = true;
        }
    });
    egui::Panel::bottom("status")
        .frame(bar)
        .show(root, |ui| panels::status::show(ui, p.status));

    if *p.show_graph {
        egui::Panel::bottom("graph")
            .frame(egui::Frame::new().fill(theme::CANVAS))
            .resizable(true)
            .default_size(280.0)
            .show(root, |ui| p.nodes.show(ui, p.doc, p.actions));
    }

    side_panels(root, p.doc, p.preview);
    centre(root, p.doc, p.preview, p.result)
}

/// The step stack on the left and the inspector on the right.
fn side_panels(root: &mut egui::Ui, doc: &mut Document, preview: &mut Preview) {
    let side = egui::Frame::new()
        .fill(theme::PANEL)
        .inner_margin(egui::Margin::same(12));
    egui::Panel::left("stack")
        .frame(side)
        .resizable(true)
        .default_size(270.0)
        .show(root, |ui| panels::stack::show(ui, doc));
    egui::Panel::right("inspector")
        .frame(side)
        .resizable(true)
        .default_size(320.0)
        .show(root, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let settings = PreviewSettings {
                    contrast: &mut preview.contrast,
                    show_seams: &mut preview.show_seams,
                    compare: &mut preview.compare,
                };
                panels::inspector::show(ui, doc, settings);
            });
        });
}

/// The preview in the remaining space. Transparent where a GPU view draws underneath.
fn centre(
    root: &mut egui::Ui,
    doc: &mut Document,
    preview: &mut Preview,
    result: &Output,
) -> Navigation {
    let view = &doc.project.view;
    let shown = Shown {
        size: result
            .texture
            .as_ref()
            .map(|t| (t.color.width(), t.color.height())),
        score: result.score,
        tiles: view.tiles,
        mode: view.mode,
        stochastic_scale: view.stochastic_scale,
        error: result.error.clone(),
    };
    let fill = if view.mode == PreviewMode::Tiled {
        theme::CANVAS
    } else {
        egui::Color32::TRANSPARENT
    };

    let nav = egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(fill))
        .show(root, |ui| preview.show(ui, &shown))
        .inner;
    if (nav.stochastic_scale - doc.project.view.stochastic_scale).abs() > f32::EPSILON {
        doc.project.view.stochastic_scale = nav.stochastic_scale;
    }

    nav
}

/// Keyboard shortcuts of the file menu.
pub fn shortcuts(ctx: &egui::Context, actions: &mut Vec<Action>) {
    let bindings = [
        (
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::O,
            Action::OpenProjectDialog,
        ),
        (Modifiers::COMMAND, Key::O, Action::OpenImageDialog),
        (
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::S,
            Action::SaveAs,
        ),
        (Modifiers::COMMAND, Key::S, Action::Save),
        (Modifiers::COMMAND, Key::E, Action::ExportPng),
    ];

    for (modifiers, key, action) in bindings {
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key))) {
            actions.push(action);
        }
    }
}

/// Files dropped on the window become open actions.
pub fn dropped_files(ctx: &egui::Context, actions: &mut Vec<Action>) {
    let dropped: Vec<PathBuf> = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path().to_path_buf())
            .filter(|p| !p.as_os_str().is_empty())
            .collect()
    });
    actions.extend(dropped.into_iter().map(Action::Open));
}
