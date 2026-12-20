//! The [`Game`] implementation: per frame, collect finished evaluations, start new ones,
//! draw the GPU preview (stochastic or 3D), build the egui panels, then carry out the panels'
//! actions.
//!
//! ```mermaid
//! flowchart LR
//!     A[poll worker] --> B[submit job if the document changed]
//!     B --> C[GPU view: stochastic or 3D]
//!     C --> D[egui panels]
//!     D --> E[navigation + file actions]
//! ```

mod actions;
mod layout;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use game_toolkit::prelude::egui;
use game_toolkit::prelude::{Color, Context, Frame, Game, Result, Ui, winit};
use seamsmith_core::material::Maps;
use seamsmith_core::metrics::SeamScore;
use seamsmith_core::project::PreviewMode;
use seamsmith_core::stochastic::Prepared;
use seamsmith_core::{Image, Texture};

use crate::document::Document;
use crate::model::{ModelScene, SceneParams};
use crate::panels::Action;
use crate::panels::nodes::NodeEditor;
use crate::panels::preview::{Navigation, Preview};
use crate::panels::status::Status;
use crate::settings::Settings;
use crate::stochastic_view::{Draw, StochasticView};
use crate::theme;
use crate::worker::{Job, Outcome, Worker};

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
    /// Stochastic GPU preview.
    stochastic: StochasticView,
    /// 3D preview.
    model: ModelScene,
    /// The node editor canvas.
    nodes: NodeEditor,
    /// Whether the node editor is open.
    show_graph: bool,
    /// The latest evaluation result.
    result: Output,
    /// What the last job was sent for.
    submitted: Option<JobKey>,
    /// Source revision of [`Preview::source_texture`].
    source_revision: u64,
    /// The central panel in framebuffer pixels, from the last frame.
    preview_rect: Option<[f32; 4]>,
    /// Last status message.
    message: String,
    /// Window title last set.
    title: String,
    /// Dev aid: where to save a screenshot before quitting, from `SEAMSMITH_SCREENSHOT`.
    screenshot: Option<PathBuf>,
    /// Seconds after start to take [`Self::screenshot`]; `SEAMSMITH_SCREENSHOT_AT`, else
    /// [`SCREENSHOT_AT`].
    screenshot_at: f32,
    /// Seconds since start, for [`Self::screenshot`].
    uptime: f32,
}

/// Default seconds after start at which `SEAMSMITH_SCREENSHOT` captures the window: long
/// enough for the first evaluation and its textures.
const SCREENSHOT_AT: f32 = 4.0;

/// What a job depends on: a change of any part needs a new one.
#[derive(Clone, Copy, PartialEq, Eq)]
struct JobKey {
    /// Document revision.
    revision: u64,
    /// Stochastic textures wanted.
    stochastic: bool,
    /// Material maps wanted.
    maps: bool,
}

/// What the last finished evaluation produced.
#[derive(Default)]
struct Output {
    /// The shown texture.
    texture: Option<Arc<Texture>>,
    /// Its seam score.
    score: Option<SeamScore>,
    /// Its stochastic textures, if asked for.
    prepared: Option<Arc<Prepared>>,
    /// Its material maps, if asked for.
    maps: Option<Arc<Maps>>,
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
            model: ModelScene::new(ctx),
            nodes: NodeEditor::default(),
            show_graph: true,
            result: Output::default(),
            submitted: None,
            source_revision: 0,
            preview_rect: None,
            message: "Ready.".into(),
            title: String::new(),
            screenshot: std::env::var_os("SEAMSMITH_SCREENSHOT").map(PathBuf::from),
            screenshot_at: std::env::var("SEAMSMITH_SCREENSHOT_AT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(SCREENSHOT_AT),
            uptime: 0.0,
        };

        if let Some(path) = std::env::args_os().nth(1) {
            app.open(Path::new(&path));
        }

        Ok(app)
    }

    fn raw_window_event(&mut self, _ctx: &mut Context, event: &winit::event::WindowEvent) -> bool {
        self.ui.on_window_event(event)
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) {
        self.sync_title(ctx);
        self.screenshot_and_quit(ctx, dt);
        self.model.tick(dt, &self.doc.project.view.model);
    }

    fn render(&mut self, ctx: &mut Context, frame: &mut Frame) {
        self.collect(ctx);
        self.submit();
        self.draw_gpu_preview(ctx, frame);
        let (actions, nav) = self.build_ui(ctx, frame);
        if let Some(nav) = nav {
            self.navigate(&nav);
        }

        for action in actions {
            self.perform(action);
        }
    }
}

impl App {
    /// Take a finished evaluation from the worker and upload its textures.
    fn collect(&mut self, ctx: &mut Context) {
        let Some(outcome) = self.worker.poll() else {
            return;
        };

        let Outcome {
            texture,
            score,
            prepared,
            maps,
            elapsed,
            ..
        } = outcome;
        self.result.elapsed = Some(elapsed);
        self.result.score = score;
        match texture {
            Ok(texture) => self.show_result(ctx, texture, prepared.as_deref(), maps.as_deref()),
            Err(e) => {
                self.result.error = Some(e);
                self.preview.texture = None;
                self.stochastic.clear();
                self.model.clear(ctx);
            }
        }

        self.result.prepared = prepared;
        self.result.maps = maps;
        self.refresh_source_texture();
    }

    /// Upload a successful result to every view that has data for it.
    fn show_result(
        &mut self,
        ctx: &mut Context,
        texture: Arc<Texture>,
        prepared: Option<&Prepared>,
        maps: Option<&Maps>,
    ) {
        self.preview.texture = Some(self.ui.ctx.load_texture(
            "result",
            colour_image(&texture.color),
            egui::TextureOptions::LINEAR_REPEAT,
        ));
        if let Some(prepared) = prepared {
            self.stochastic.upload(&ctx.gfx, &texture.color, prepared);
        }

        if let Some(maps) = maps {
            self.model.upload(ctx, &texture.color, maps);
        }

        self.result.texture = Some(texture);
        self.result.error = None;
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
                colour_image(&source.texture.color),
                egui::TextureOptions::LINEAR_REPEAT,
            ));
        }
    }

    /// Send a job when the document changed, or when a mode came on that needs data the last
    /// job did not produce. Switching to a mode that needs less sends nothing.
    fn submit(&mut self) {
        let mode = self.doc.project.view.mode;
        let key = JobKey {
            revision: self.doc.revision,
            stochastic: mode == PreviewMode::Stochastic,
            maps: mode == PreviewMode::Model,
        };
        let Some(node) = self.doc.shown_node() else {
            return;
        };

        if let Some(last) = self.submitted
            && last.revision == key.revision
            && (last.stochastic || !key.stochastic)
            && (last.maps || !key.maps)
        {
            return;
        }

        self.submitted = Some(key);
        self.worker.submit(Job {
            generation: 0,
            graph: self.doc.project.graph.clone(),
            node,
            sources: self.doc.sources.clone(),
            stochastic: key.stochastic,
            material: key.maps.then(|| self.doc.project.material.clone()),
        });
    }

    /// Clear the window and queue the GPU view of the current mode under the panels.
    fn draw_gpu_preview(&mut self, ctx: &mut Context, frame: &mut Frame) {
        let mode = self.doc.project.view.mode;
        let rect = self.preview_rect.filter(|_| self.result.error.is_none());
        if let (PreviewMode::Model, Some(rect)) = (mode, rect) {
            let scene = SceneParams {
                rect,
                view: &self.doc.project.view.model,
                material: &self.doc.project.material,
            };
            self.model.prepare_frame(ctx, &scene);
        }

        let queue = ctx.gfx.queue().clone();
        let mut painter = frame.painter(&mut ctx.gfx);
        painter.clear(Color::hex(0x0E_10_14));
        match (mode, rect) {
            (PreviewMode::Model, Some(_)) => self.model.draw(&mut painter),
            (PreviewMode::Stochastic, Some(rect)) if self.stochastic.is_ready() => {
                let draw = Draw {
                    rect,
                    scale: self.doc.project.view.stochastic_scale,
                    stochastic: true,
                    contrast: self.preview.contrast,
                    pan: self.preview.stochastic_pan,
                };
                self.stochastic.draw(&mut painter, &queue, draw);
            }
            _ => {}
        }
    }

    /// Build all panels; returns the actions they asked for and the preview's navigation.
    fn build_ui(
        &mut self,
        ctx: &mut Context,
        frame: &mut Frame,
    ) -> (Vec<Action>, Option<Navigation>) {
        let mut actions = Vec::new();
        let status = Status {
            message: &self.message,
            size: self
                .result
                .texture
                .as_ref()
                .map(|t| (t.color.width(), t.color.height())),
            elapsed: self.result.elapsed,
            busy: self.worker.is_busy(),
        };
        let mut nav = None;
        let (doc, preview, nodes, show_graph) = (
            &mut self.doc,
            &mut self.preview,
            &mut self.nodes,
            &mut self.show_graph,
        );
        let (settings, result) = (&self.settings, &self.result);

        self.ui.run(&mut ctx.gfx, frame, |ectx| {
            layout::shortcuts(ectx, &mut actions);
            layout::dropped_files(ectx, &mut actions);
            ectx.root_ui(|root| {
                let mut panels = layout::Panels {
                    doc: &mut *doc,
                    preview: &mut *preview,
                    nodes: &mut *nodes,
                    show_graph: &mut *show_graph,
                    settings,
                    result,
                    status: &status,
                    actions: &mut actions,
                };
                nav = Some(layout::layout(root, &mut panels));
            });
        });

        if let Some(nav) = &nav {
            let ppp = self.ui.ctx.pixels_per_point();
            let r = nav.rect;
            self.preview_rect = Some([
                r.min.x * ppp,
                r.min.y * ppp,
                r.width() * ppp,
                r.height() * ppp,
            ]);
        }

        (actions, nav)
    }

    /// Apply the preview's orbit, zoom and reset to the 3D camera.
    fn navigate(&mut self, nav: &Navigation) {
        if self.doc.project.view.mode != PreviewMode::Model {
            return;
        }

        if nav.reset {
            self.model.reset_view();
        }

        self.model.orbit(nav.orbit.x, nav.orbit.y, nav.zoom);
    }

    /// With `SEAMSMITH_SCREENSHOT` set, save the window to that PNG after
    /// [`Self::screenshot_at`] seconds and quit a second later: a way to look at the GUI where the
    /// desktop forbids screenshots of other windows.
    fn screenshot_and_quit(&mut self, ctx: &mut Context, dt: f32) {
        let before = self.uptime;
        self.uptime += dt;
        let Some(path) = &self.screenshot else {
            return;
        };

        let at = self.screenshot_at;
        if before < at && self.uptime >= at {
            ctx.gfx.request_screenshot(path.clone());
        } else if self.uptime >= at + 1.0 {
            ctx.quit();
        }
    }

    /// Keep the window title on the document's name.
    fn sync_title(&mut self, ctx: &Context) {
        let dirty = if self.doc.dirty { " •" } else { "" };
        let title = format!("{}{dirty} — seamsmith", self.doc.title());
        if title != self.title {
            ctx.window.set_title(&title);
            self.title = title;
        }
    }
}

/// `img` as an egui sRGB colour image.
fn colour_image(img: &Image) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([img.width(), img.height()], &img.to_rgba8_srgb())
}
