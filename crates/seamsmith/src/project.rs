//! The `.nova` project file: sources, the op graph and view settings.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::graph::Graph;
use crate::material::MaterialSettings;

/// Comment block written at the top of every project file.
const HEADER: &str = "# seamsmith project\n";

/// Everything a saved document holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[nova(name = "seamsmith-project", version = "1.0.0")]
pub struct Project {
    /// Source image paths, relative to the project file where possible.
    #[nova(default = "[]")]
    #[serde(default)]
    pub sources: Vec<String>,
    /// The op graph.
    #[serde(default)]
    pub graph: Graph,
    /// How the preview was set up.
    #[serde(default)]
    pub view: View,
    /// How the material maps of the 3D preview and export are derived.
    #[serde(default)]
    pub material: MaterialSettings,
}

/// What the centre of the editor shows.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, novafile::NovaSchema,
)]
pub enum PreviewMode {
    /// The texture repeated in a flat grid.
    #[default]
    Tiled,
    /// The texture through the stochastic tiling shader.
    Stochastic,
    /// The texture as a lit material on a 3D model.
    Model,
}

/// The model of the 3D preview.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, novafile::NovaSchema,
)]
pub enum Shape {
    /// Latitude/longitude sphere: the texture wraps once around, pinching at the poles.
    #[default]
    UvSphere,
    /// Inflated cube: six undistorted-ish faces, no poles, seams where faces meet.
    CubeSphere,
    /// A cube with the texture on every face.
    Cube,
    /// A torus: the texture wraps continuously in both directions.
    Torus,
    /// A cylinder: wraps around, open top and bottom.
    Cylinder,
    /// A large ground plane seen at a slant: tiling and mip behaviour in the distance.
    Plane,
}

/// How the texture is laid onto the 3D model.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, novafile::NovaSchema,
)]
pub enum Projection {
    /// The model's own UVs: shows the seams and poles a UV-mapped asset would have.
    #[default]
    Uv,
    /// Projected along the model's three axes and blended by the normal: no seams, at the
    /// cost of some ghosting where two projections mix.
    Triplanar,
}

/// Settings of the 3D preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct ModelView {
    /// The model.
    #[serde(default)]
    pub shape: Shape,
    /// How the texture is laid onto the model.
    #[serde(default)]
    pub projection: Projection,
    /// Texture repetitions across each UV axis of the model; triplanar, across each cube
    /// face's worth of the model.
    #[nova(default = "1.0")]
    pub repeat: f32,
    /// Spin the model slowly.
    #[nova(default = "true")]
    pub auto_rotate: bool,
    /// Circle a point light around the model, to bring out bumps and highlights.
    #[nova(default = "true")]
    pub moving_light: bool,
}

impl Default for ModelView {
    fn default() -> Self {
        Self {
            shape: Shape::default(),
            projection: Projection::default(),
            repeat: 1.0,
            auto_rotate: true,
            moving_light: true,
        }
    }
}

/// Preview settings saved with the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct View {
    /// What the centre shows.
    #[serde(default)]
    pub mode: PreviewMode,
    /// Repetitions per axis in the tiled preview, `1..=8`.
    #[nova(default = "3")]
    pub tiles: u32,
    /// Texture repetitions across the stochastic preview's height.
    #[nova(default = "6.0")]
    pub stochastic_scale: f32,
    /// The 3D preview.
    #[serde(default)]
    pub model: ModelView,
    /// The v1 stochastic toggle, read from old files only and folded into [`Self::mode`]
    /// by [`Project::from_text`].
    #[serde(default, skip_serializing)]
    pub stochastic: Option<bool>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            mode: PreviewMode::default(),
            tiles: 3,
            stochastic_scale: 6.0,
            model: ModelView::default(),
            stochastic: None,
        }
    }
}

/// Failures reading or writing project files.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// File access failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The text is not a valid project (syntax or schema), or could not be encoded.
    #[error("{0}")]
    Format(String),
}

impl Project {
    /// Parse project text, checking it against the schema.
    ///
    /// # Errors
    ///
    /// [`Error::Format`] if the text is not NOVA or does not fit the project schema.
    pub fn from_text(text: &str) -> Result<Self, Error> {
        let mut project: Self = novafile::serde::from_str_with_schema(
            text,
            &<Self as novafile::NovaSchema>::novafile_schema(),
        )
        .map_err(|e| Error::Format(e.to_string()))?;
        if project.view.stochastic.take() == Some(true) {
            project.view.mode = PreviewMode::Stochastic;
        }

        Ok(project)
    }

    /// The project as NOVA text.
    ///
    /// # Errors
    ///
    /// [`Error::Format`] if encoding fails.
    pub fn to_text(&self) -> Result<String, Error> {
        let body = novafile::serde::to_string(self).map_err(|e| Error::Format(e.to_string()))?;
        Ok(format!("{HEADER}{body}"))
    }

    /// Read and validate the project at `path`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if the file cannot be read, [`Error::Format`] if it is not a valid project.
    pub fn load(path: &Path) -> Result<Self, Error> {
        Self::from_text(&std::fs::read_to_string(path)?)
    }

    /// Write the project to `path`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if writing fails, [`Error::Format`] if encoding fails.
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        std::fs::write(path, self.to_text()?)?;
        Ok(())
    }
}

/// `source` as stored in a project at `project`: relative to its directory if it lies inside.
#[must_use]
pub fn relative_source(project: &Path, source: &Path) -> String {
    let base = project.parent().unwrap_or(Path::new(""));
    source
        .strip_prefix(base)
        .unwrap_or(source)
        .to_string_lossy()
        .into_owned()
}

/// The file a stored `source` entry names, resolved against the project at `project`.
#[must_use]
pub fn resolve_source(project: &Path, source: &str) -> PathBuf {
    let path = Path::new(source);
    if path.is_absolute() {
        return path.to_path_buf();
    }

    project.parent().unwrap_or(Path::new("")).join(path)
}

#[cfg(test)]
mod tests {
    //! Projects round-trip through NOVA text.

    use super::*;
    use crate::ops::{Op, Quilt};

    /// Every op kind and view setting survives save and load.
    #[test]
    fn round_trip() {
        let mut graph = Graph::with_source(0);
        let mut last = graph.output.unwrap();
        for op in Op::catalogue() {
            last = graph.chain_insert_after(last, op);
        }

        graph.get_mut(last).unwrap().bypass = true;
        let _ = graph.chain_insert_after(
            last,
            Op::Quilt(Quilt {
                seed: 42,
                ..Quilt::default()
            }),
        );
        let project = Project {
            sources: vec!["bark.jpg".into()],
            graph,
            view: View {
                mode: PreviewMode::Model,
                tiles: 2,
                stochastic_scale: 3.5,
                model: ModelView {
                    shape: Shape::Torus,
                    projection: Projection::Triplanar,
                    repeat: 2.0,
                    auto_rotate: false,
                    moving_light: true,
                },
                stochastic: None,
            },
            material: MaterialSettings {
                bump: 5.5,
                ..MaterialSettings::default()
            },
        };

        let text = project.to_text().unwrap();
        assert_eq!(Project::from_text(&text).unwrap(), project, "{text}");
    }

    /// Projects written by earlier versions still load, taking defaults for what they lack:
    /// here a v1 file, before preview modes, the 3D view, materials and node positions.
    #[test]
    fn loads_older_projects() {
        let v1 = "\
sources: [bark.jpg]
graph:
  nodes:
    - id: 0
      op: !Source
        index: 0
      inputs: []
      bypass: false
    - id: 1
      op: !Offset
        x: 0.5
        y: 0.5
      inputs: [0]
      bypass: true
  output: 1
  next_id: 2
view:
  tiles: 2
  stochastic: true
  stochastic_scale: 4.0
";
        let project = Project::from_text(v1).expect("v1 project loads");
        assert_eq!(project.graph.nodes.len(), 2);
        assert_eq!(project.view.tiles, 2);
        assert_eq!(project.view.mode, PreviewMode::Stochastic);
        assert_eq!(project.view.stochastic, None);
        assert_eq!(project.view.model, ModelView::default());
        assert_eq!(project.material, MaterialSettings::default());
    }

    /// Text that breaks the schema is rejected.
    #[test]
    fn rejects_wrong_types() {
        let project = Project {
            graph: Graph::with_source(0),
            ..Project::default()
        };
        let text = project
            .to_text()
            .unwrap()
            .replace("tiles: 3", "tiles: \"three\"");
        assert!(Project::from_text(&text).is_err(), "{text}");
    }

    /// Relative paths resolve next to the project file.
    #[test]
    fn source_paths() {
        let project = Path::new("/work/wood.nova");
        assert_eq!(
            relative_source(project, Path::new("/work/img/a.png")),
            "img/a.png"
        );
        assert_eq!(
            resolve_source(project, "img/a.png"),
            PathBuf::from("/work/img/a.png")
        );
        assert_eq!(
            resolve_source(project, "/abs/b.png"),
            PathBuf::from("/abs/b.png")
        );
    }
}
