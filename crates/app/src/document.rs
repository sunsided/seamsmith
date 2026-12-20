//! The open document: the project, its loaded source images, and the UI selection.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use seamsmith_core::project::{Project, relative_source, resolve_source};
use seamsmith_core::{Graph, NodeId, Op, Source, Texture};

/// The project being edited plus what the UI derives from it.
pub struct Document {
    /// The saved state.
    pub project: Project,
    /// Where the project was loaded from or last saved; `None` for an unsaved one.
    pub path: Option<PathBuf>,
    /// Absolute paths of the loaded sources, parallel to [`Document::sources`].
    pub source_paths: Vec<PathBuf>,
    /// Loaded source images, indexed like the project's source list.
    pub sources: Vec<Source>,
    /// The node the inspector edits and the preview shows.
    pub selected: Option<NodeId>,
    /// Bumped on every edit; the app re-evaluates when it changes.
    pub revision: u64,
    /// Saved state differs from the current one.
    pub dirty: bool,
    /// Revision for the next loaded source.
    next_source_revision: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            project: Project::default(),
            path: None,
            source_paths: Vec::new(),
            sources: Vec::new(),
            selected: None,
            revision: 0,
            dirty: false,
            next_source_revision: 1,
        }
    }
}

impl Document {
    /// Load `path` as source 0. A first image gets a fresh one-node graph; later ones replace
    /// source 0 and keep the graph and other sources, so one setup can be tried on many
    /// photos.
    ///
    /// # Errors
    ///
    /// Fails if the image cannot be read or decoded.
    pub fn open_image(&mut self, path: &Path) -> Result<()> {
        let texture = Texture::load(path).with_context(|| format!("loading {}", path.display()))?;
        let source = self.make_source(texture);

        if self.sources.is_empty() || self.project.graph.nodes.is_empty() {
            self.project.graph = Graph::with_source(0);
            self.selected = self.project.graph.output;
            self.sources.clear();
            self.source_paths.clear();
            self.project.sources.clear();
        }

        let entry = path.to_string_lossy().into_owned();
        if self.sources.is_empty() {
            self.sources.push(source);
            self.source_paths.push(path.to_path_buf());
            self.project.sources.push(entry);
        } else {
            self.sources[0] = source;
            self.source_paths[0] = path.to_path_buf();
            self.project.sources[0] = entry;
        }

        self.touch();
        Ok(())
    }

    /// Load `path` as an additional source and return its slot, for a new source node.
    ///
    /// # Errors
    ///
    /// Fails if the image cannot be read or decoded.
    pub fn add_source(&mut self, path: &Path) -> Result<u32> {
        let texture = Texture::load(path).with_context(|| format!("loading {}", path.display()))?;
        let source = self.make_source(texture);
        let slot = u32::try_from(self.sources.len()).context("too many sources")?;
        self.sources.push(source);
        self.source_paths.push(path.to_path_buf());
        self.project
            .sources
            .push(path.to_string_lossy().into_owned());
        self.touch();
        Ok(slot)
    }

    /// Load the project at `path` and its sources.
    ///
    /// # Errors
    ///
    /// Fails if the project or any of its sources cannot be read.
    pub fn open_project(&mut self, path: &Path) -> Result<()> {
        let project = Project::load(path).with_context(|| format!("loading {}", path.display()))?;
        let paths: Vec<PathBuf> = project
            .sources
            .iter()
            .map(|s| resolve_source(path, s))
            .collect();
        let mut sources = Vec::new();
        for p in &paths {
            let texture =
                Texture::load(p).with_context(|| format!("loading source {}", p.display()))?;
            sources.push(self.make_source(texture));
        }

        self.selected = project.graph.output;
        self.project = project;
        self.sources = sources;
        self.source_paths = paths;
        self.path = Some(path.to_path_buf());
        self.touch();
        self.dirty = false;
        Ok(())
    }

    /// Save the project to `path`, storing sources relative to it, and remember the path.
    ///
    /// # Errors
    ///
    /// Fails if encoding or writing fails.
    pub fn save(&mut self, path: &Path) -> Result<()> {
        self.project.sources = self
            .source_paths
            .iter()
            .map(|s| relative_source(path, s))
            .collect();
        self.project
            .save(path)
            .with_context(|| format!("saving {}", path.display()))?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(())
    }

    /// Record an edit.
    pub fn touch(&mut self) {
        self.revision += 1;
        self.dirty = true;
    }

    /// The node the preview shows: the selection if valid, else the graph output.
    pub fn shown_node(&self) -> Option<NodeId> {
        self.selected
            .filter(|&id| self.project.graph.get(id).is_some())
            .or(self.project.graph.output)
    }

    /// Insert `op` after the selected step (or at the end of the chain) and select it.
    pub fn add_step(&mut self, op: Op) {
        let graph = &mut self.project.graph;
        let Some(after) = self
            .selected
            .filter(|&id| graph.get(id).is_some())
            .or(graph.output)
        else {
            return;
        };

        self.selected = Some(graph.chain_insert_after(after, op));
        self.touch();
    }

    /// A [`Source`] for `image` with a fresh revision.
    fn make_source(&mut self, texture: Texture) -> Source {
        let revision = self.next_source_revision;
        self.next_source_revision += 1;
        Source {
            revision,
            texture: Arc::new(texture),
        }
    }

    /// Display name: the project file name, else the first source's, else "untitled".
    pub fn title(&self) -> String {
        self.path
            .as_deref()
            .or(self.source_paths.first().map(PathBuf::as_path))
            .and_then(Path::file_name)
            .map_or_else(|| "untitled".into(), |n| n.to_string_lossy().into_owned())
    }
}
