//! The app's file actions: dialogs, open, save and export.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use game_toolkit::prelude::egui;
use seamsmith_core::Op;
use seamsmith_core::material;
use seamsmith_core::ops::SourceSlot;

use super::App;
use crate::document::Document;
use crate::export;
use crate::panels::Action;

impl App {
    /// Carry out one panel action, reporting the outcome in the status bar.
    pub(super) fn perform(&mut self, action: Action) {
        let result = match action {
            Action::OpenImageDialog => pick(&image_dialog()).map_or(Ok(()), |p| {
                self.open(&p);
                Ok(())
            }),
            Action::OpenProjectDialog => pick(&project_dialog()).map_or(Ok(()), |p| {
                self.open(&p);
                Ok(())
            }),
            Action::Open(path) => {
                self.open(&path);
                Ok(())
            }
            Action::Save => self.save(false),
            Action::SaveAs => self.save(true),
            Action::ExportPng => self.export_png(),
            Action::ExportBundle => self.export_bundle(),
            Action::ExportMaps => self.export_maps(),
            Action::AddSourceDialog(pos) => self.add_source(pos),
        };

        if let Err(e) = result {
            self.message = format!("Error: {e:#}");
        }
    }

    /// Open an image or (by extension `.nova`) a project.
    pub(super) fn open(&mut self, path: &Path) {
        let is_project = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("nova"));
        let result = if is_project {
            self.doc.open_project(path)
        } else {
            self.doc.open_image(path)
        };
        match result {
            Ok(()) => {
                self.settings.remember(path);
                self.preview.zoom = None;
                self.preview.pan = egui::Vec2::ZERO;
                self.model.reset_view();
                self.message = format!("Opened {}", path.display());
            }
            Err(e) => self.message = format!("Error: {e:#}"),
        }
    }

    /// Save the project, asking for a path when `ask` or when it has none.
    fn save(&mut self, ask: bool) -> anyhow::Result<()> {
        let path = match (&self.doc.path, ask) {
            (Some(path), false) => path.clone(),
            _ => match project_dialog()
                .set_file_name(format!("{}.nova", stem(&self.doc)))
                .save_file()
            {
                Some(path) => path,
                None => return Ok(()),
            },
        };

        self.doc.save(&path)?;
        self.settings.remember(&path);
        self.message = format!("Saved {}", path.display());
        Ok(())
    }

    /// Export the shown image as a 16-bit PNG.
    fn export_png(&mut self) -> anyhow::Result<()> {
        let texture = self
            .result
            .texture
            .clone()
            .ok_or_else(|| anyhow::anyhow!("nothing to export yet"))?;
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{}.png", stem(&self.doc)))
            .save_file()
        else {
            return Ok(());
        };

        export::png(&texture.color, &path, true)?;
        self.message = format!("Exported {}", path.display());
        Ok(())
    }

    /// Export texture, Gaussianised texture, LUT, shader and manifest into a folder.
    fn export_bundle(&mut self) -> anyhow::Result<()> {
        let texture = self
            .result
            .texture
            .clone()
            .ok_or_else(|| anyhow::anyhow!("nothing to export yet"))?;
        let prepared = match &self.result.prepared {
            Some(p) => Arc::clone(p),
            None => Arc::new(seamsmith_core::stochastic::prepare(&texture.color)),
        };
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return Ok(());
        };

        export::bundle(&dir, &stem(&self.doc), &texture.color, &prepared)?;
        self.message = format!("Exported stochastic bundle to {}", dir.display());
        Ok(())
    }

    /// Export the height, normal and ORM maps (shipped or derived) into a folder.
    fn export_maps(&mut self) -> anyhow::Result<()> {
        let texture = self
            .result
            .texture
            .clone()
            .ok_or_else(|| anyhow::anyhow!("nothing to export yet"))?;
        let maps = match &self.result.maps {
            Some(m) => Arc::clone(m),
            None => Arc::new(material::derive(&texture, &self.doc.project.material)),
        };
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return Ok(());
        };

        export::material_maps(&dir, &stem(&self.doc), &maps)?;
        self.message = format!("Exported material maps to {}", dir.display());
        Ok(())
    }

    /// Ask for an image and add it as a source node at node-editor position `pos`.
    fn add_source(&mut self, pos: [f32; 2]) -> anyhow::Result<()> {
        let Some(path) = pick(&image_dialog()) else {
            return Ok(());
        };

        let slot = self.doc.add_source(&path)?;
        let graph = &mut self.doc.project.graph;
        let id = graph.add(Op::Source(SourceSlot { index: slot }), Vec::new());
        if let Some(node) = graph.get_mut(id) {
            node.position = Some(pos);
        }

        self.doc.selected = Some(id);
        self.settings.remember(&path);
        self.message = format!("Added source {}", path.display());
        Ok(())
    }
}

/// Run a file-open dialog.
fn pick(dialog: &rfd::FileDialog) -> Option<PathBuf> {
    dialog.clone().pick_file()
}

/// Dialog filtered to images.
fn image_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter(
        "Images",
        &["png", "jpg", "jpeg", "tga", "bmp", "webp", "tif", "tiff"],
    )
}

/// Dialog filtered to projects.
fn project_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("seamsmith project", &["nova"])
}

/// File stem for saved and exported files.
fn stem(doc: &Document) -> String {
    let title = doc.title();
    Path::new(&title)
        .file_stem()
        .map_or(title.clone(), |s| s.to_string_lossy().into_owned())
}
