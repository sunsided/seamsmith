//! The editor's panels: menu and toolbar, the step stack, the inspector, the preview and the
//! status bar. Panels edit the [`Document`](crate::document::Document) directly and return
//! [`Action`]s for what needs the app (file dialogs, I/O).

pub mod inspector;
pub mod menu;
pub mod nodes;
pub mod preview;
pub mod stack;
pub mod status;

use std::path::PathBuf;

use game_toolkit::prelude::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke};

use crate::theme;

/// Something a panel asks the app to do after the frame's UI is built.
#[derive(Clone, Debug)]
pub enum Action {
    /// Ask for an image file and open it.
    OpenImageDialog,
    /// Ask for a project file and open it.
    OpenProjectDialog,
    /// Open this image or project file directly.
    Open(PathBuf),
    /// Save to the current path, or ask for one.
    Save,
    /// Ask for a path and save there.
    SaveAs,
    /// Ask for a path and export the shown image as PNG.
    ExportPng,
    /// Ask for a folder and export the stochastic bundle.
    ExportBundle,
    /// Ask for a folder and export the derived material maps.
    ExportMaps,
    /// Ask for an image and add it as a source node at this node-editor position.
    AddSourceDialog([f32; 2]),
}

/// A rounded card frame, highlighted with the accent when `selected`.
pub fn card(selected: bool) -> Frame {
    Frame::new()
        .fill(if selected {
            theme::CARD.gamma_multiply(1.25)
        } else {
            theme::CARD
        })
        .stroke(Stroke::new(
            1.0,
            if selected {
                theme::ACCENT
            } else {
                Color32::from_rgb(0x2A, 0x2F, 0x3A)
            },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
}

/// A small upper-case section title.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .small()
            .strong()
            .color(theme::MUTED),
    );
    ui.add_space(2.0);
}
