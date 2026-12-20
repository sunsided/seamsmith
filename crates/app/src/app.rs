//! The [`Game`] implementation: per frame, collect finished evaluations, start new ones,
//! draw the GPU preview, build the egui panels, then carry out the panels' actions.
//!
//! ```mermaid
//! flowchart LR
//!     A[poll worker] --> B[submit job if the document changed]
//!     B --> C[GPU stochastic view]
//!     C --> D[egui panels]
//!     D --> E[file actions]
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use game_toolkit::prelude::egui::{self, Key, KeyboardShortcut, Modifiers};
use game_toolkit::prelude::{Color, Context, Frame, Game, Result, Ui, winit};
use seamsmith_core::Image;
use seamsmith_core::metrics::SeamScore;
use seamsmith_core::stochastic::Prepared;

use crate::document::Document;
use crate::panels::inspector::PreviewSettings;
use crate::panels::preview::{Preview, Shown};
use crate::panels::status::Status;
use crate::panels::{self, Action};
use crate::settings::Settings;
use crate::stochastic_view::{Draw, StochasticView};
use crate::worker::{Job, Outcome, Worker};
use crate::{export, theme};

/// The editor.
pub struct App {
    /// egui on the toolkit's renderer.
    ui: Ui,
    /// The open document.
    doc: Document,
    /// Background evaluation.
    worker: Worker,
    /// Recent files.
    settings: Settings,
    /// Tiled preview state and egui textures.
    preview: Preview,
    /// GPU preview.
    stochastic: StochasticView,
    /// The latest evaluation result.
    result: Result_,
    /// Document revision the last job was sent for.
    submitted: Option<(u64, bool)>,
    /// Source revision of [`Preview::source_texture`].
    source_revision: u64,
    /// The central panel in framebuffer pixels, from the last frame.
    preview_rect: Option<[f32; 4]>,
    /// Last status message.
    message: String,
    /// Window title last set.
    title: String,
}

/// What the last finished evaluation produced.
#[derive(Default)]
struct Result_ {
    /// The shown image.
    image: Option<Arc<Image>>,
    /// Its seam score.
    score: Option<SeamScore>,
    /// Its stochastic textures, if asked for.
    prepared: Option<Arc<Prepared>>,
    /// Why there is no image.
    error: Option<String>,
    /// How long it took.
    elapsed: Option<Duration>,
}

impl Game for App {
    fn init(ctx: &mut Context) -> Result<Self> {
        let ui = Ui::new(&ctx.gfx)?;
        theme::apply(&ui.ctx);
        let mut app = Self {
            ui,
            doc: Document::default(),
            worker: Worker::spawn(),
            settings: Settings::load(),
            preview: Preview::default(),
            stochastic: StochasticView::new(&ctx.gfx),
            result: Result_::default(),
            submitted: None,
            source_revision: 0,
            preview_rect: None,
            message: "Ready.".into(),
            title: String::new(),
        };

        if let Some(path) = std::env::args_os().nth(1) {
            app.open(Path::new(&path));
        }

        Ok(app)
    }

    fn raw_window_event(&mut self, _ctx: &mut Context, event: &winit::event::WindowEvent) -> bool {
        self.ui.on_window_event(event)
    }

    fn update(&mut self, ctx: &mut Context, _dt: f32) {
        self.sync_title(ctx);
    }

    fn render(&mut self, ctx: &mut Context, frame: &mut Frame) {
        self.collect(ctx);
        self.submit();
        self.draw_gpu_preview(ctx, frame);
        let actions = self.build_ui(ctx, frame);
        for action in actions {
            self.perform(action);
        }
    }
}

impl App {
    /// Take a finished evaluation from the worker and upload its textures.
    fn collect(&mut self, ctx: &Context) {
        let Some(outcome) = self.worker.poll() else {
            return;
        };

        let Outcome {
            image,
            score,
            prepared,
            elapsed,
            ..
        } = outcome;
        self.result.elapsed = Some(elapsed);
        self.result.score = score;
        match image {
            Ok(image) => {
                self.preview.texture = Some(self.ui.ctx.load_texture(
                    "result",
                    colour_image(&image),
                    egui::TextureOptions::LINEAR_REPEAT,
                ));
                if let Some(prepared) = &prepared {
                    self.stochastic.upload(&ctx.gfx, &image, prepared);
                }

                self.result.image = Some(image);
                self.result.error = None;
            }
            Err(e) => {
                self.result.error = Some(e);
                self.preview.texture = None;
                self.stochastic.clear();
            }
        }

        self.result.prepared = prepared;
        self.refresh_source_texture();
    }

    /// Re-upload the comparison texture when the first source changed.
    fn refresh_source_texture(&mut self) {
        let Some(source) = self.doc.sources.first() else {
            self.preview.source_texture = None;
            return;
        };

        if source.revision != self.source_revision {
            self.source_revision = source.revision;
            self.preview.source_texture = Some(self.ui.ctx.load_texture(
                "source",
                colour_image(&source.image),
                egui::TextureOptions::LINEAR_REPEAT,
            ));
        }
    }

    /// Send a job when the document changed, or when stochastic mode came on (it needs the
    /// prepared textures). Turning it off needs no new job.
    fn submit(&mut self) {
        let stochastic = self.doc.project.view.stochastic;
        let key = (self.doc.revision, stochastic);
        let Some(node) = self.doc.shown_node() else {
            return;
        };

        match self.submitted {
            Some(last) if last == key => return,
            Some((revision, _)) if revision == key.0 && !stochastic => {
                self.submitted = Some(key);
                return;
            }
            _ => {}
        }

        self.submitted = Some(key);
        self.worker.submit(Job {
            generation: 0,
            graph: self.doc.project.graph.clone(),
            node,
            sources: self.doc.sources.clone(),
            stochastic,
        });
    }

    /// Queue the stochastic view under the panels, when it is on and has textures.
    fn draw_gpu_preview(&mut self, ctx: &mut Context, frame: &mut Frame) {
        let queue = ctx.gfx.queue().clone();
        let mut painter = frame.painter(&mut ctx.gfx);
        painter.clear(Color::hex(0x0E_10_14));

        let view = &self.doc.project.view;
        if !view.stochastic || !self.stochastic.is_ready() || self.result.error.is_some() {
            return;
        }

        if let Some(rect) = self.preview_rect {
            let draw = Draw {
                rect,
                scale: view.stochastic_scale,
                stochastic: true,
                contrast: self.preview.contrast,
                pan: self.preview.stochastic_pan,
            };
            self.stochastic.draw(&mut painter, &queue, draw);
        }
    }

    /// Build all panels; returns the actions they asked for.
    fn build_ui(&mut self, ctx: &mut Context, frame: &mut Frame) -> Vec<Action> {
        let mut actions = Vec::new();
        let ui = &mut self.ui;
        let (doc, preview, settings, result) = (
            &mut self.doc,
            &mut self.preview,
            &self.settings,
            &self.result,
        );
        let status = Status {
            message: &self.message,
            size: result.image.as_ref().map(|i| (i.width(), i.height())),
            elapsed: result.elapsed,
            busy: self.worker.is_busy(),
        };
        let mut preview_rect = None;

        ui.run(&mut ctx.gfx, frame, |ectx| {
            shortcuts(ectx, &mut actions);
            dropped_files(ectx, &mut actions);
            ectx.root_ui(|root| {
                preview_rect = Some(layout(
                    root,
                    doc,
                    preview,
                    settings,
                    result,
                    &status,
                    &mut actions,
                ));
            });
        });

        if let Some(rect) = preview_rect {
            let ppp = self.ui.ctx.pixels_per_point();
            self.preview_rect = Some([
                rect.min.x * ppp,
                rect.min.y * ppp,
                rect.width() * ppp,
                rect.height() * ppp,
            ]);
        }

        actions
    }

    /// Carry out one panel action, reporting the outcome in the status bar.
    fn perform(&mut self, action: Action) {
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
        };

        if let Err(e) = result {
            self.message = format!("Error: {e:#}");
        }
    }

    /// Open an image or (by extension `.nova`) a project.
    fn open(&mut self, path: &Path) {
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
        let image = self
            .result
            .image
            .clone()
            .ok_or_else(|| anyhow::anyhow!("nothing to export yet"))?;
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{}.png", stem(&self.doc)))
            .save_file()
        else {
            return Ok(());
        };

        export::png(&image, &path, true)?;
        self.message = format!("Exported {}", path.display());
        Ok(())
    }

    /// Export texture, Gaussianised texture, LUT, shader and manifest into a folder.
    fn export_bundle(&mut self) -> anyhow::Result<()> {
        let image = self
            .result
            .image
            .clone()
            .ok_or_else(|| anyhow::anyhow!("nothing to export yet"))?;
        let prepared = match &self.result.prepared {
            Some(p) => Arc::clone(p),
            None => Arc::new(seamsmith_core::stochastic::prepare(&image)),
        };
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return Ok(());
        };

        export::bundle(&dir, &stem(&self.doc), &image, &prepared)?;
        self.message = format!("Exported stochastic bundle to {}", dir.display());
        Ok(())
    }

    /// Keep the window title on the document's name.
    fn sync_title(&mut self, ctx: &Context) {
        let title = format!(
            "{}{} — seamsmith",
            self.doc.title(),
            if self.doc.dirty { " •" } else { "" }
        );
        if title != self.title {
            ctx.window.set_title(&title);
            self.title = title;
        }
    }
}

/// Lay out all panels around the preview; returns the preview's rectangle in points.
fn layout(
    root: &mut egui::Ui,
    doc: &mut Document,
    preview: &mut Preview,
    settings: &Settings,
    result: &Result_,
    status: &Status<'_>,
    actions: &mut Vec<Action>,
) -> egui::Rect {
    let bar = egui::Frame::new()
        .fill(theme::PANEL)
        .inner_margin(egui::Margin::symmetric(10, 6));
    egui::Panel::top("menu").frame(bar).show(root, |ui| {
        if let Some(view) = panels::menu::show(ui, doc, &settings.recent, actions) {
            doc.project.view = view;
            doc.dirty = true;
        }
    });
    egui::Panel::bottom("status")
        .frame(bar)
        .show(root, |ui| panels::status::show(ui, status));

    let side = egui::Frame::new()
        .fill(theme::PANEL)
        .inner_margin(egui::Margin::same(12));
    egui::Panel::left("stack")
        .frame(side)
        .resizable(true)
        .default_size(270.0)
        .show(root, |ui| panels::stack::show(ui, doc));
    let stochastic = doc.project.view.stochastic;
    egui::Panel::right("inspector")
        .frame(side)
        .resizable(true)
        .default_size(310.0)
        .show(root, |ui| {
            let settings = PreviewSettings {
                contrast: &mut preview.contrast,
                show_seams: &mut preview.show_seams,
                compare: &mut preview.compare,
                stochastic,
            };
            panels::inspector::show(ui, doc, settings);
        });

    let shown = Shown {
        size: result.image.as_ref().map(|i| (i.width(), i.height())),
        score: result.score,
        tiles: doc.project.view.tiles,
        stochastic: stochastic.then_some(doc.project.view.stochastic_scale),
        error: result.error.clone(),
    };
    let centre = egui::Frame::new().fill(if stochastic {
        egui::Color32::TRANSPARENT
    } else {
        theme::CANVAS
    });
    egui::CentralPanel::default()
        .frame(centre)
        .show(root, |ui| {
            let (rect, repeats) = preview.show(ui, &shown);
            if let Some(repeats) =
                repeats.filter(|r| (r - doc.project.view.stochastic_scale).abs() > f32::EPSILON)
            {
                doc.project.view.stochastic_scale = repeats;
            }

            rect
        })
        .inner
}

/// Keyboard shortcuts of the file menu.
fn shortcuts(ctx: &egui::Context, actions: &mut Vec<Action>) {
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
fn dropped_files(ctx: &egui::Context, actions: &mut Vec<Action>) {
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

/// `img` as an egui sRGB colour image.
fn colour_image(img: &Image) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([img.width(), img.height()], &img.to_rgba8_srgb())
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
